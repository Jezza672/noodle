# Should Noodle move from egui to gpui?

Research note, 2026-12-06. No app code changed. The question: should `noodle-app`
(and `noodle-plugin`'s editor) move from egui 0.36 to gpui, Zed's UI framework?
The priorities, in order: power, then performance, then maintainability.

## Recommendation

**Don't migrate. Fix the idle repaint bug found below, tune egui, and look at gpui
again when the conditions at the end are met.**

- **Power.** Most of the power we could save comes from a one-line bug, not from
  egui. An idle Noodle window draws at the full display rate (60 fps) for as long as
  the app is open. That costs ~20 % of a core on an M2 running on battery. Once the
  bug is fixed (tested locally, not committed), the same idle window uses ~0–2 % of a
  core. gpui has better power management built in, but on top of a fixed egui it
  could save a few percent of a core at most.
- **Performance.** The UI is not the expensive part. With the engine off, a
  138-node project costs 2.4–2.8 ms of CPU per frame, even when it is forced to draw
  every frame. With a sounding graph, the engine's worker threads use 5–30 times more
  CPU than the UI. gpui has no custom shaders and no way to plug in wgpu, so the
  spectrum, spectrogram and waveforms would get *fewer* drawing options than egui's
  `egui_wgpu::Callback` gives them.
- **Maintainability.** gpui has no current crates.io release from Zed, and its own
  docs promise breaking changes between versions. It cannot open a window inside a
  host's window, so the CLAP/VST3/AU editor (`noodle-plugin`, through
  `egui-baseview`) could not move. We would end up with two UI stacks. The migration
  would also mean rewriting about 55k lines of UI and 26k lines of UI tests and
  usability routes. Both depend on egui's input model and accessibility tree.

A staged hybrid, with gpui for some windows and egui for others, is not practical in
one process. Both frameworks want to own the main thread's run loop on macOS (gpui's
`Application::run`, and eframe/winit's `EventLoop`). So a migration would be a
rewrite of each whole window, not one view at a time.

## What we measured

Setup: Apple M2 (Mac14,2), macOS 26.3, on battery, 60 Hz display. The app ran with a
throwaway `HOME` whose preferences chose the **virtual output** (`audio.output =
"virtual"`). A `sample` of the process showed a `noodle virtual output` thread and no
CoreAudio I/O thread, so nothing played on the speakers. CPU % comes from `top` (100 %
is one core). Frame counts and causes came from temporary instrumentation in
`App::ui`, which logged frames/s, `ctx.repaint_causes()` and eframe's
`frame.info().cpu_usage`. The instrumentation was reverted afterwards.

| Case (release build unless noted) | Frames/s | CPU per frame (eframe) | Process CPU |
|---|---|---|---|
| Empty project, engine on, idle, **as shipped** (dev profile) | 4 for ~10 s, then **60 for good** | — | **~20 %** |
| Same, with the bug patched (dev profile) | 4.2 | — | 0.1 % |
| Same, with the bug patched (release) | 4.2 | 2.0–2.4 ms | 1.5–1.9 % |
| Empty project, forced to repaint every frame | 60 | 1.2 ms | 12–13 % |
| `examples/sine.ron`, engine sounding (meters moving), patched | **~50** (intended ≤ 30) | 1.8–2.0 ms | 16 % |
| `glass-ambient.ron` (138 nodes), engine **off**, idle | 0 (asleep) | — | 0.0 % |
| `glass-ambient.ron`, engine off, forced to repaint every frame | 60 | 2.4–2.5 ms | 17–19 % |
| `breakbeat-run.ron` (116 nodes), engine off, forced to repaint every frame | 60 | 2.7–2.8 ms | 18–24 % |
| `glass-ambient.ron`, engine on, patched | ~42 | 4.9–5.3 ms | **150–175 %**, mostly the six `noodle-worker` threads and the virtual output; 66 % after 40 s |

### The idle bug

`Session::next_deadline` (`crates/noodle-app/src/session.rs:2899`) adds
`idle_since + RELAX_AFTER` (10 s) as a deadline every frame. After 10 idle seconds
that time is in the past, and `soonest.max(now)` turns it into "now". So
`App::show` (`app.rs:958`) asks egui for a repaint on every frame, and an idle
window renders at vsync forever. `sample` shows the main thread waiting in
`CAMetalLayer nextDrawable` nearly all the time: it presents every frame. This breaks
the promise in [transport-and-devices.md](../architecture/transport-and-devices.md)
("Idle cost": an idle project should run about one frame a second, plus the editor's
liveness repaints).

The fix we tested only adds the deadline while it is still in the future:

```rust
if let Some(since) = self.idle_since
    && since + RELAX_AFTER > now
{
    at(since + RELAX_AFTER);
}
```

`follow_monitoring` already checks `idle_long()` on every frame that runs, and the
1 s health deadline keeps frames coming, so the buffer still relaxes. This deserves
its own PR, with a regression test: an idle session's `next_deadline` must be at least
~1 s away after `RELAX_AFTER`. It does not belong in this research branch.

### Other egui-side findings

- **The meter frame cap isn't held.** `editor::body::METER_FRAME` is 1/30 s, but a
  sounding graph draws at ~50 fps. Both repaint causes are `request_repaint_after`
  calls (`app.rs:958` and `editor/mod.rs:701`). We did not find the cause. It may be
  how eframe on macOS combines `request_repaint_after` with vsync-blocking
  `get_current_texture`. Holding the cap at 30 would cut the active UI cost by about
  40 %.
- **The 250 ms idle poll** (`body::IDLE_POLL`, the 4.2 fps in the table) exists only
  to catch sound that starts without input. The audio thread already counts
  `Telemetry::activity`. A non-real-time watcher, or the existing `Doorbell` pattern,
  could wake the UI when the count moves, and the idle window could then sleep
  completely. That saves the last ~1–2 % at idle.
- **Engine workers, not the UI, dominate a sounding project.** In `glass-ambient`,
  the six workers each sampled as busy for most of the 3 s. No UI framework changes
  that. It is worth a separate look (spinning workers? the playback cache filling?).

## How the UI is built today (to size a migration)

| Part | Size | Tied to egui by |
|---|---|---|
| UI code in `noodle-app/src` that uses egui | ~54.7k lines, ~150 files | Everything: `Ui`, `Response`, `Painter`, ids, memory |
| `Session` and other egui-free code (`session/`, `session.rs`, …) | ~29.1k lines | Nothing; views return `Edit`s. This part survives as is. |
| Tests, `testkit.rs`, `acceptance.rs`, `stories/` | ~26.1k lines; 1249 `#[test]`, 632 of them in files that use `egui_kittest::Harness`; 42 route files | `Harness`, egui `Event`s, and **egui's AccessKit tree** (`stories/surface.rs` sorts actions by accessibility role) |
| Plugin editor `noodle-plugin/src/gui.rs` | 300 lines, but it shows the app's editor layout | `egui-baseview`, a child window of the host's window |
| Theme and widgets (`theme.rs`, `widgets/`) | ~5k lines | Custom-painted sliders, dropdowns, graphs and a panner |

Custom painting is everywhere: 576 references to `painter`/`Painter` and 211 to
`Shape`/`Mesh`/`line_segment`/`rect_filled`/`circle_filled` outside tests. This
covers the node canvas (`editor/draw.rs`, `body.rs`, `layout.rs`), the timeline,
waveforms and warped waves, the piano roll, automation lanes, the envelope and filter
graphs (`widgets/graph.rs`), the mixer and the panner. Stock egui widgets are used
too: ~170 buttons, 265 labels, 47 `TextEdit`s, 41 menus, 20 scroll areas, 14 windows
or modals and 254 tooltips. Today the meters, scopes and spectrum use CPU-tessellated
egui meshes. There are no `egui_wgpu::Callback`s yet.

Data from the audio thread already reaches the UI framework-neutrally. The engine
writes plan-time telemetry channels (relaxed atomics and lock-free rings). The UI
thread calls `Telemetry::gather` each frame, and `SpectrumAnalyser` does its FFT on
the UI thread. None of that would change with gpui: a gpui view would read the same
hub in `render`/`paint`, and `cx.notify()` or `request_animation_frame` would replace
`request_repaint_after`.

## gpui as of 2026-12-06

From primary sources: the `crates/gpui*` tree in `zed-industries/zed` at `344bcda`
(2026-12-06), crates.io, and the GitHub discussion below.

### Power and the repaint model

gpui is a hybrid. Views are `Entity`s whose `render` builds a new element tree, but
only views that were `notify()`'d (or whose parent was) re-render. Untouched views
reuse their layout, prepaint and paint from the last frame (view caching). The whole
scene is still drawn on the GPU each frame; the saving is CPU work for views that
didn't change.

Frame pacing is demand-driven and power-aware (`window.rs`, `gpui_macos/src/window.rs`,
`display_link.rs`):

- Frames are drawn only on demand: a dirty window, next-frame callbacks, a requested
  presentation, or high-rate input. Idle display-link ticks "must neither consume a
  frame slot nor wake a demand-driven frame source". The macOS display link stops
  when no window subscribes, or when the window is occluded.
- `WindowOptions` has `inactive_frame_interval` and `low_power_frame_interval`
  (each about 30 fps by default) and a thermal limit (about 60 fps under serious
  pressure). gpui reads macOS Low Power Mode and the thermal state itself.
- `request_animation_frame` is the way to animate continuously. Decorative animation
  should respect `App::reduce_motion`.

This is better than eframe's defaults. With eframe we would have to add low-power
throttling and an inactive-window cap ourselves, by reading the power state and
lengthening our own `request_repaint_after` intervals, which is a small change. But
once the idle bug is fixed, Noodle already sleeps at idle. So the gain is limited to
the active case (meters moving while the window is in the background or the Mac is in
Low Power Mode), and egui can get that too.

Note that much of this pacing code is recent (2026). Older Zed builds were known to
keep the display link running. If we ever adopt gpui, measure it again rather than
assume.

### Custom drawing and performance

- `canvas(prepaint, paint)` gives low-level access. Inside it there are `paint_quad`
  (rounded, bordered, with gradients), `paint_path` (fills and strokes built with
  `PathBuilder` on `lyon_path`, rasterised on the GPU), `paint_image`, `paint_svg`,
  glyphs, shadows and `paint_layer`. Hit-testing goes through `insert_hitbox`.
- **The primitives are a fixed set**: `Shadow`, `Quad`, `Path`, `Underline`, the
  sprite types, and `Surface` (`scene.rs`). There is **no custom shader and no
  user-supplied wgpu/Metal pass**. `paint_surface` takes only a macOS
  `CVPixelBuffer`. Each platform has its own renderer: Metal (`gpui_macos`), Direct3D
  11 (`gpui_d3d11` on Windows) and wgpu (`gpui_wgpu` on Linux), so there is no
  common GPU API to hook into.
- So the spectrogram (120 columns of history) would be a `RenderImage` swapped every
  frame, through the sprite atlas, or a grid of quads. A waveform would be a path or
  per-pixel quads. In egui we can do the same with meshes today, or move them onto
  the GPU with `egui_wgpu::Callback` (`CallbackTrait::prepare`/`paint`, in egui-wgpu
  0.36). That is a better path for spectra and waveforms.
- Text is gpui's strength: font-kit/CoreText, DirectWrite and cosmic-text shaping,
  plus a full `InputHandler` IME. But gpui core has no text field. One comes from
  gpui-component, or you write your own.

### Maintainability

- **Releases.** The last `gpui` Zed published on crates.io is **0.2.2, from
  2025-10-22**. Main says `version = "0.2.2"` but **cannot be published**, because
  the workspace pins git dependencies (wgpu at a git rev, Zed's font-kit fork, and
  others). In [zed#55271](https://github.com/zed-industries/zed/discussions/55271) a
  user explains this (2026-08-19). A Zed staff reply (2026-10-30) says automated
  weekly releases are being set up, "soon". The new
  [`zed-industries/gpui`](https://github.com/zed-industries/gpui) repo has only a
  README: "See you in a few weeks" (2026-11-23). The crate README says: "pre-1.0.
  There will often be breaking changes between versions."
- **What people use in practice.** [`gpui-component`](https://github.com/longbridge/gpui-component)
  (Longbridge, Apache-2.0, 60+ components, 0.12.0 on 2026-11-30, weekly releases)
  depends on **`gpui-pre`**. That is a weekly snapshot of Zed main republished by the
  gpui-component maintainer (0.3.15 = `zed@a36d485`). There is also a community fork,
  [`gpui-ce`](https://crates.io/crates/gpui-ce). Using either means we depend on a
  third party re-publishing Zed's main branch every week, with breaking changes.
- **Widgets.** gpui core gives `div` (flexbox through taffy), text, images, SVG,
  lists, `uniform_list`, `canvas`, anchored popovers, and drag and drop. Buttons,
  inputs, menus, sliders, dropdowns and tooltips come from gpui-component (Apache-2.0)
  or are written by hand. Zed's own `ui` crate is GPL-3.0-or-later (compatible with
  us) but is tied to Zed's theme and settings, so it isn't really reusable.
- **Licence.** gpui is Apache-2.0, which may be combined into a GPLv3 program. No
  problem there.
- **Platforms.** macOS (Metal), Windows (D3D11), and Linux (Wayland and X11 over
  wgpu: Vulkan or GL). Zed ships all three, so all three are production-grade. iOS
  and web backends exist and are experimental. CI would need the same system
  dependencies Zed's does.
- **Accessibility.** Upstream gpui now integrates AccessKit (`_accessibility.rs`,
  with macOS, Windows and AT-SPI adapters). Nodes are reported only when they have a
  stable `ElementId` and a `role`, so every widget has to opt in. Our usability
  scorer reads egui's AccessKit tree in tests (`stories/surface.rs`, ADR 0011).
  Under gpui it would have to read a tree that is built only when assistive
  technology asks for it. That needs a test hook nobody has written yet.
- **Testing.** The `test-support` feature gives `TestAppContext` and
  `VisualTestContext`, with `simulate_click`, keystrokes, and a deterministic
  executor. That is workable, but `testkit.rs` and all 632 harness tests would be
  rewritten against a different input and focus model.
- **Embedding (the blocker).** gpui owns the application run loop
  (`Application::run`), and `WindowOptions` has no parent-window handle. The only
  embedding API, `attach_native_view`, goes the other way: a native view *inside* a
  gpui window. Noodle as a CLAP/VST3/AU plugin (`noodle-plugin/src/gui.rs`) needs its
  editor in the host's window, inside the host's run loop. Today `egui-baseview` does
  that. gpui can't, so the plugin would keep egui, and we would maintain the editor
  twice.
- **Build weight.** gpui on main pulls in taffy, lyon, font-kit, cosmic-text (Linux),
  wgpu (Linux), the AccessKit adapters, a Metal/D3D11 renderer each, and Zed utility
  crates (`gpui_util`, `sum_tree` and others). For comparison, eframe with all targets
  is ~390 unique crates (~175 on one target), and `noodle-app`'s whole tree is ~300 on
  macOS. We didn't build gpui here. Expect a heavier, git- or snapshot-pinned tree,
  and an MSRV that tracks the latest stable Rust (the README asks for it; `gpui-ce`
  needs 1.95).

## Migration size, if we did it anyway

- **Rewrite:** ~55k lines of egui UI. Moving from immediate mode to entities and
  views usually grows code, so expect ~60–80k lines of gpui. The node canvas,
  timeline, piano roll and graphs move to `canvas` and custom `Element`s. The
  `Edit`-returning style maps onto `cx.emit` or callbacks into a `Session` entity.
- **Rewrite:** `testkit.rs`, 632 harness tests, 42 usability routes, and the
  scorer's surface classifier (~26k lines). The scorecard's history would break,
  because the action counts depend on the input model.
- **Keep:** `Session` and the egui-free ~29k lines, the engine, and telemetry.
- **Keep as egui:** the plugin editor (no parent-window embedding), so egui stays a
  dependency.
- **Effort:** months, not weeks. At one PR per view, it's roughly 40–60 PRs. Until
  each whole window is done, nothing ships, since no in-process hybrid is possible.

## Risks if we migrated

1. Upstream churn: weekly snapshot releases, breaking changes, and no 1.0 promise.
2. We maintain two UI stacks, because of the plugin editor.
3. No GPU extension point, so spectra and waveforms can't go faster than
   quads/paths/images.
4. The usability scorecard loses continuity, and its tree reader must be rebuilt.
5. CI build time and MSRV pressure on all three platforms.

## What to do instead (in order)

1. **Fix the idle deadline bug** (`session.rs:2899`) in its own PR, with a test. It
   is the largest power win available: ~20 % of a core to ~0–2 % on an idle,
   visible window.
2. **Find out why the meter cap runs at ~50 fps instead of 30**, and hold it. That
   cuts the active UI CPU by about 40 %.
3. **Throttle while on battery and in the background.** Read Low Power Mode or the
   thermal state (`NSProcessInfo`) and whether the window has focus or is occluded
   (`ViewportInfo`). Stretch `METER_FRAME` to 1/15–1/20 s then. This is gpui's best
   power feature, rebuilt in ~50 lines.
4. **Wake on telemetry instead of polling** (replace the 250 ms `IDLE_POLL`).
5. **Move the spectrum, spectrogram and long waveforms onto the GPU with
   `egui_wgpu::Callback`** only if profiling ever shows their meshes matter. Today a
   138-node graph costs ~2.5 ms of CPU per frame, so it isn't urgent.
6. **Look at the engine workers' CPU in a sounding project.** At 150 %+ it dwarfs
   every UI number above.

## When to reconsider gpui, and the first spike then

Look again if all of these are true:

- Zed has published gpui from its own repo on a regular cadence for about six months.
- Either gpui can open a window inside a host's window, or Noodle no longer needs a
  plugin editor.
- Profiling shows UI CPU, not the engine, is the main cost after steps 1–4.

If it is reconsidered, do this **spike** (2–3 days, a throwaway crate outside the
workspace, nothing merged):

- Build a gpui window that draws the `glass-ambient` node graph from `noodle-core`'s
  `Project`: node boxes, ports, wires as paths, and live meters fed from a
  `Telemetry` hub running the real engine on the virtual output.
- Add one Spectrum body that draws a 128-column curve plus a 120-column spectrogram.
- Measure on the same M2, on battery: idle and active CPU and frames/s, and CPU per
  frame. Compare with the egui numbers in the table above, after the egui fixes.
- Check the `TestAppContext` story: can one usability route (`s16_spectral_cross`)
  be expressed in it? Can its accessibility tree be read in a test?

## Sources

- gpui source, `zed-industries/zed` main at `344bcda` (2026-12-06):
  [`crates/gpui`](https://github.com/zed-industries/zed/tree/main/crates/gpui)
  (`README.md`, `_accessibility.rs`, `window.rs` frame pacing and `paint_*`,
  `scene.rs` primitives, `elements/canvas.rs`, `path_builder.rs`, `platform.rs`
  `WindowOptions`/`attach_native_view`),
  [`crates/gpui_macos/src/display_link.rs`](https://github.com/zed-industries/zed/blob/main/crates/gpui_macos/src/display_link.rs),
  `crates/gpui_windows`, `crates/gpui_linux`, `crates/gpui_wgpu`, the workspace
  `Cargo.toml` (git dependencies).
- [crates.io: gpui](https://crates.io/crates/gpui) (0.2.2, 2025-10-22),
  [gpui-pre](https://crates.io/crates/gpui-pre),
  [gpui-ce](https://crates.io/crates/gpui-ce),
  [gpui-component](https://crates.io/crates/gpui-component).
- [zed-industries/zed discussion #55271: publishing GPUI](https://github.com/zed-industries/zed/discussions/55271).
- [zed-industries/gpui](https://github.com/zed-industries/gpui) (README only, 2026-11-23).
- [longbridge/gpui-component](https://github.com/longbridge/gpui-component).
- egui-wgpu 0.36.2 `renderer.rs` (`Callback::new_paint_callback`, `CallbackTrait`).
- Noodle: [docs/architecture/ui.md](../architecture/ui.md),
  [transport-and-devices.md](../architecture/transport-and-devices.md) ("Idle cost"),
  [ADR 0011](../adr/0011-usability-routes-drive-only-the-ui.md),
  [crates.md](../crates.md).
