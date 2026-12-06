//! The editor driven like a user would: pointer and keyboard events into a
//! real [`Session`], checking the project that results.

use crate::testkit::{click, double_click, drag_with as drag, press, wheel};
use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use noodle_core::{Command, Connection, Endpoint, Frame, FrameId, Node, NodeId, Position};
use noodle_engine::OUTPUT_ID;
use noodle_nodes::REROUTE_ID;

use super::layout::{NODE_WIDTH, Scene, Side};
use super::{EditorState, show};
use crate::session::{Edit, Session};

struct Rig {
    session: Session,
    editor: EditorState,
    /// Every edit the editor has returned.
    log: Vec<Edit>,
}

type H = Harness<'static, Rig>;

fn rig() -> H {
    rig_with(false)
}

/// `with_button` puts another focusable widget beside the canvas, as the
/// real window has, so Tab has somewhere else to go.
fn rig_with(with_button: bool) -> H {
    let rig = Rig {
        session: Session::new(crate::session::Nodes::all()),
        editor: EditorState::default(),
        log: Vec::new(),
    };
    let mut h = Harness::builder()
        .with_size(Vec2::new(1000.0, 700.0))
        // Like a real display, so two clicks can make a double click.
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            move |ui, rig: &mut Rig| {
                if with_button {
                    let _ = ui.button("Elsewhere");
                }
                let edits = show(ui, &mut rig.editor, &rig.session);
                rig.log.extend(edits.iter().cloned());
                rig.session.edit(edits);
                rig.editor.retain_existing(&rig.session);
            },
            rig,
        );
    h.run();
    h
}

fn add(h: &mut H, node: Node) -> NodeId {
    let session = &mut h.state_mut().session;
    let id = session.new_node_id();
    session.edit([Edit::Apply(Command::AddNode { id, node })]);
    id
}

fn connect(h: &mut H, from: NodeId, from_port: &str, to: NodeId, to_port: &str) {
    h.state_mut()
        .session
        .edit([Edit::Apply(Command::Connect(Connection {
            from: Endpoint::new(from, from_port),
            to: Endpoint::new(to, to_port),
        }))]);
}

fn source(h: &H, node: NodeId, port: &str) -> Option<Endpoint> {
    let graph = h.state().session.project().graph();
    graph.source(&Endpoint::new(node, port)).cloned()
}

fn position(h: &H, node: NodeId) -> Position {
    h.state()
        .session
        .project()
        .graph()
        .node(node)
        .unwrap()
        .position
}

/// Where a graph point is on screen.
fn screen(h: &H, p: Pos2) -> Pos2 {
    let editor = &h.state().editor;
    editor.view.on(editor.canvas).to_screen(p)
}

fn scene(h: &H) -> Scene {
    let session = &h.state().session;
    Scene::build(
        session.project(),
        session.registry(),
        h.state().editor.group,
    )
}

fn socket(h: &H, node: NodeId, side: Side, key: &str) -> Pos2 {
    let scene = scene(h);
    let socket = scene.node(node).unwrap().port(side, key).unwrap().socket;
    screen(h, socket)
}

/// A point inside a node's header.
fn title(h: &H, node: NodeId) -> Pos2 {
    let rect = scene(h).node(node).unwrap().rect;
    screen(h, rect.min + Vec2::new(rect.width() / 2.0, 8.0))
}

fn empty_space(h: &H) -> Pos2 {
    screen(h, Pos2::new(700.0, 550.0))
}

#[test]
fn draws_every_kind_of_thing() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let reroute = add(&mut h, Node::new(REROUTE_ID).at(220.0, 40.0));
    let unknown = add(&mut h, Node::new("no.such.type").at(300.0, 0.0));
    connect(&mut h, sine, "out", reroute, "in");
    connect(&mut h, reroute, "out", unknown, "in");
    h.state_mut().session.edit([Edit::Apply(Command::AddFrame {
        id: FrameId(1),
        frame: Frame {
            label: "Synth".into(),
            position: Position { x: -20.0, y: -50.0 },
            width: 600.0,
            height: 300.0,
        },
    })]);
    h.run();
    // The canvas and three nodes, a frame, two wires and a problem are all
    // drawn without panicking, and the editor changed nothing by itself.
    assert!(h.state().log.is_empty());
    assert_eq!(h.state().session.diagnostics().len(), 1);
}

#[test]
fn dragging_from_an_output_to_an_input_connects_them() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let gain = add(&mut h, Node::new("noodle.util.gain").at(300.0, 0.0));
    h.run();
    let from = socket(&h, sine, Side::Output, "out");
    let to = socket(&h, gain, Side::Input, "in");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[from, from.lerp(to, 0.5), to],
    );
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(sine, "out")));
    assert_eq!(
        h.state().log,
        [Edit::Apply(Command::Connect(Connection {
            from: Endpoint::new(sine, "out"),
            to: Endpoint::new(gain, "in"),
        }))]
    );
}

#[test]
fn dragging_from_an_input_to_an_output_connects_them_too() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let gain = add(&mut h, Node::new("noodle.util.gain").at(300.0, 0.0));
    h.run();
    let from = socket(&h, gain, Side::Input, "gain");
    // Dropped anywhere on the node: its only output.
    let to = title(&h, sine);
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[from, from.lerp(to, 0.5), to],
    );
    assert_eq!(source(&h, gain, "gain"), Some(Endpoint::new(sine, "out")));
}

#[test]
fn a_connected_input_picks_its_wire_up() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let gain = add(&mut h, Node::new("noodle.util.gain").at(300.0, 0.0));
    connect(&mut h, sine, "out", gain, "in");
    h.run();

    // Move the wire's end to another input.
    let from = socket(&h, gain, Side::Input, "in");
    let to = socket(&h, gain, Side::Input, "gain");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[from, from + Vec2::new(-40.0, 30.0), to],
    );
    assert_eq!(source(&h, gain, "in"), None);
    assert_eq!(source(&h, gain, "gain"), Some(Endpoint::new(sine, "out")));
    h.state_mut().session.undo();
    assert_eq!(
        source(&h, gain, "in"),
        Some(Endpoint::new(sine, "out")),
        "one undo step"
    );

    // Drop it on nothing to disconnect.
    let from = socket(&h, gain, Side::Input, "in");
    let away = empty_space(&h);
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[from, from.lerp(away, 0.5), away],
    );
    assert_eq!(source(&h, gain, "in"), None);
    assert_eq!(h.state().session.project().graph().connections().count(), 0);
}

#[test]
fn an_audio_output_cant_connect_to_its_own_node() {
    let mut h = rig();
    let gain = add(&mut h, Node::new("noodle.util.gain").at(0.0, 0.0));
    h.run();
    let from = socket(&h, gain, Side::Output, "out");
    let to = socket(&h, gain, Side::Input, "in");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[from, from + Vec2::new(30.0, 50.0), to],
    );
    assert!(h.state().log.is_empty());
}

#[test]
fn dragging_a_node_moves_it_as_one_undo_step() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(10.0, 20.0));
    let other = add(&mut h, Node::new("noodle.osc.sine").at(300.0, 20.0));
    h.run();
    let start = title(&h, sine);
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(20.0, 10.0),
            start + Vec2::new(50.0, 40.0),
        ],
    );
    assert_eq!(position(&h, sine), Position { x: 60.0, y: 60.0 });
    assert_eq!(position(&h, other), Position { x: 300.0, y: 20.0 });
    assert!(matches!(h.state().log.last(), Some(Edit::EndDrag)));
    assert!(h.state().log.iter().any(|e| matches!(e, Edit::Drag(_))));
    assert_eq!(
        h.state().editor.selected.iter().collect::<Vec<_>>(),
        [&sine]
    );
    assert_eq!(h.state().editor.active, Some(sine));

    h.state_mut().session.undo();
    assert_eq!(position(&h, sine), Position { x: 10.0, y: 20.0 });
}

#[test]
fn moving_follows_the_zoom() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    h.state_mut().editor.view.zoom = 2.0;
    h.run();
    let start = title(&h, sine);
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(30.0, 0.0),
            start + Vec2::new(100.0, 0.0),
        ],
    );
    assert_eq!(position(&h, sine), Position { x: 50.0, y: 0.0 });
}

#[test]
fn box_select_takes_the_nodes_it_touches() {
    let mut h = rig();
    let a = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let b = add(&mut h, Node::new("noodle.osc.sine").at(250.0, 0.0));
    let c = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 300.0));
    h.run();
    let start = screen(&h, Pos2::new(-20.0, -20.0));
    // Across the first node and into the corner of the second.
    let end = screen(&h, Pos2::new(260.0, 30.0));
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[start, start.lerp(end, 0.5), end],
    );
    let selected: Vec<_> = h.state().editor.selected.iter().copied().collect();
    assert_eq!(selected, [a, b]);

    // Shift adds.
    let start = screen(&h, Pos2::new(-20.0, 280.0));
    let end = screen(&h, Pos2::new(20.0, 320.0));
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::SHIFT,
        &[start, start.lerp(end, 0.5), end],
    );
    assert_eq!(h.state().editor.selected.len(), 3);

    // Ctrl removes.
    let start = screen(&h, Pos2::new(240.0, -20.0));
    let end = screen(&h, Pos2::new(270.0, 20.0));
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::COMMAND,
        &[start, start.lerp(end, 0.5), end],
    );
    let selected: Vec<_> = h.state().editor.selected.iter().copied().collect();
    assert_eq!(selected, [a, c]);
}

#[test]
fn the_monitor_button_monitors_without_selecting() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let out = add(&mut h, Node::new(OUTPUT_ID).at(250.0, 0.0));
    h.run();
    let button = |h: &H, node| {
        let geom = scene(h).node(node).unwrap().clone();
        let at = super::monitor_button(h.state().session.project(), &geom);
        at.map(|rect| screen(h, rect.center()))
    };
    // An Output has no audio out to listen to.
    assert!(button(&h, out).is_none());
    let p = button(&h, sine).expect("a sine has a monitor button");
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(h.state().session.monitored(), [sine]);
    assert!(h.state().editor.selected.is_empty());
    click(&mut h, p, Modifiers::NONE);
    assert!(h.state().session.monitored().is_empty());
    click(&mut h, p, Modifiers::COMMAND);
    assert_eq!(
        h.state().session.monitor_mode(),
        crate::session::MonitorMode::Exclusive
    );
}

#[test]
fn clicking_selects_and_shift_toggles() {
    let mut h = rig();
    let a = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let b = add(&mut h, Node::new("noodle.osc.sine").at(250.0, 0.0));
    h.run();
    let p = title(&h, a);
    click(&mut h, p, Modifiers::NONE);
    assert_eq!(h.state().editor.active, Some(a));
    let p = title(&h, b);
    click(&mut h, p, Modifiers::SHIFT);
    assert_eq!(h.state().editor.selected.len(), 2);
    assert_eq!(h.state().editor.active, Some(b));
    let p = title(&h, a);
    click(&mut h, p, Modifiers::SHIFT);
    assert_eq!(h.state().editor.selected.iter().collect::<Vec<_>>(), [&b]);
    let p = empty_space(&h);
    click(&mut h, p, Modifiers::NONE);
    assert!(h.state().editor.selected.is_empty());
    assert_eq!(h.state().editor.active, None);
}

/// A sine into a gain, and a straight vertical stroke across the wire.
fn wired(h: &mut H) -> (NodeId, NodeId, [Pos2; 3]) {
    let sine = add(h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let gain = add(h, Node::new("noodle.util.gain").at(400.0, 0.0));
    connect(h, sine, "out", gain, "in");
    h.run();
    let from = socket(h, sine, Side::Output, "out");
    let to = socket(h, gain, Side::Input, "in");
    let x = (from.x + to.x) / 2.0;
    let mid = (from.y + to.y) / 2.0;
    (
        sine,
        gain,
        [
            Pos2::new(x, mid - 60.0),
            Pos2::new(x, mid),
            Pos2::new(x, mid + 60.0),
        ],
    )
}

#[test]
fn ctrl_right_drag_cuts_the_wires_it_crosses() {
    let mut h = rig();
    let (_, gain, stroke) = wired(&mut h);
    // A plain right-drag does nothing.
    drag(&mut h, PointerButton::Secondary, Modifiers::NONE, &stroke);
    assert!(source(&h, gain, "in").is_some());
    drag(
        &mut h,
        PointerButton::Secondary,
        Modifiers::COMMAND,
        &stroke,
    );
    assert_eq!(source(&h, gain, "in"), None);
}

#[test]
fn a_cut_that_misses_changes_nothing() {
    let mut h = rig();
    let (_, gain, stroke) = wired(&mut h);
    let beside = stroke.map(|p| p + Vec2::new(0.0, 200.0));
    drag(
        &mut h,
        PointerButton::Secondary,
        Modifiers::COMMAND,
        &beside,
    );
    assert!(source(&h, gain, "in").is_some());
    assert!(h.state().log.is_empty());
}

#[test]
fn shift_right_drag_puts_a_reroute_on_the_wire() {
    let mut h = rig();
    let (sine, gain, stroke) = wired(&mut h);
    drag(&mut h, PointerButton::Secondary, Modifiers::SHIFT, &stroke);
    let reroute = source(&h, gain, "in").unwrap().node;
    let graph = h.state().session.project().graph();
    assert_eq!(graph.node(reroute).unwrap().type_id, REROUTE_ID);
    assert_eq!(source(&h, reroute, "in"), Some(Endpoint::new(sine, "out")));
    assert!(h.state().session.diagnostics().is_empty());
    // Centred where the stroke crossed.
    let rect = scene(&h).node(reroute).unwrap().rect;
    assert!((screen(&h, rect.center()) - stroke[1]).length() < 2.0);
    h.state_mut().session.undo();
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(sine, "out")));
}

#[test]
fn x_deletes_the_selection_and_undo_brings_it_back() {
    let mut h = rig();
    let (sine, gain, _) = wired(&mut h);
    let p = title(&h, sine);
    click(&mut h, p, Modifiers::NONE);
    let before = h.state().session.project().clone();
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::X);
    let graph = h.state().session.project().graph();
    assert!(graph.node(sine).is_none());
    assert!(graph.node(gain).is_some());
    assert_eq!(graph.connections().count(), 0);
    assert!(h.state().editor.selected.is_empty());
    h.state_mut().session.undo();
    assert_eq!(h.state().session.project(), &before);
}

#[test]
fn backspace_deletes_the_selection_like_delete() {
    let mut h = rig();
    let (sine, _, _) = wired(&mut h);
    let p = title(&h, sine);
    click(&mut h, p, Modifiers::NONE);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::Backspace);
    assert!(h.state().session.project().graph().node(sine).is_none());
}

#[test]
fn double_clicking_a_wire_breaks_it_as_one_undo_step() {
    let mut h = rig();
    let (sine, gain, stroke) = wired(&mut h);
    double_click(&mut h, stroke[1]);
    assert_eq!(source(&h, gain, "in"), None);
    h.state_mut().session.undo();
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(sine, "out")));
}

#[test]
fn double_clicking_beside_a_wire_changes_nothing() {
    let mut h = rig();
    let (_, gain, stroke) = wired(&mut h);
    double_click(&mut h, stroke[1] + Vec2::new(0.0, 200.0));
    assert!(source(&h, gain, "in").is_some());
}

#[test]
fn delete_with_nothing_selected_does_nothing() {
    let mut h = rig();
    wired(&mut h);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::Delete);
    assert!(h.state().log.is_empty());
}

#[test]
fn shift_d_duplicates_with_the_wires_between_the_copies() {
    let mut h = rig();
    let (sine, gain, _) = wired(&mut h);
    let output = add(&mut h, Node::new(OUTPUT_ID).at(700.0, 0.0));
    connect(&mut h, gain, "out", output, "in");
    h.run();
    // Select the sine and the gain, but not the output.
    let p = title(&h, sine);
    click(&mut h, p, Modifiers::NONE);
    let p = title(&h, gain);
    click(&mut h, p, Modifiers::SHIFT);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::SHIFT, Key::D);

    let graph = h.state().session.project().graph();
    assert_eq!(graph.nodes().count(), 5);
    let copies: Vec<NodeId> = h.state().editor.selected.iter().copied().collect();
    assert_eq!(copies.len(), 2);
    assert!(!copies.contains(&sine) && !copies.contains(&gain));
    let (sine_copy, gain_copy) = (copies[0], copies[1]);
    assert_eq!(graph.node(sine_copy).unwrap().type_id, "noodle.osc.sine");
    assert_eq!(
        source(&h, gain_copy, "in"),
        Some(Endpoint::new(sine_copy, "out"))
    );
    // The output still listens to the original.
    assert_eq!(source(&h, output, "in"), Some(Endpoint::new(gain, "out")));
    assert_eq!(position(&h, sine_copy), Position { x: 30.0, y: 30.0 });
    assert_eq!(h.state().editor.active, Some(gain_copy));

    // One undo removes both copies.
    h.state_mut().session.undo();
    assert_eq!(h.state().session.project().graph().nodes().count(), 3);
}

#[test]
fn shift_d_on_a_frame_copies_what_is_in_it() {
    let mut h = rig();
    let (sine, gain, _) = wired(&mut h);
    let outside = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 400.0));
    h.run();
    let p = title(&h, sine);
    click(&mut h, p, Modifiers::NONE);
    let p = title(&h, gain);
    click(&mut h, p, Modifiers::SHIFT);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::COMMAND, Key::J);
    let (frame_id, frame) = {
        let (id, frame) = h.state().session.project().frames().next().unwrap();
        (id, frame.clone())
    };

    // Select just the frame, by its title, and copy it.
    let p = empty_space(&h);
    click(&mut h, p, Modifiers::NONE);
    let label = screen(
        &h,
        Pos2::new(frame.position.x + 30.0, frame.position.y + 8.0),
    );
    click(&mut h, label, Modifiers::NONE);
    assert!(h.state().editor.selected.is_empty());
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::SHIFT, Key::D);

    let project = h.state().session.project();
    assert_eq!(project.frames().count(), 2);
    // The sine and gain are copied, with the wire between them, and the
    // sine outside the frame isn't.
    assert_eq!(project.graph().nodes().count(), 5);
    assert_eq!(project.graph().connections().count(), 2);
    let (copy_id, copy) = project.frames().find(|(id, _)| *id != frame_id).unwrap();
    // Below the original, not overlapping it.
    assert_eq!(copy.position.x, frame.position.x);
    assert_eq!(copy.position.y, frame.position.y + frame.height + 20.0);
    assert_eq!(copy.width, frame.width);
    let copies: Vec<NodeId> = project
        .graph()
        .nodes()
        .map(|(id, _)| id)
        .filter(|id| ![sine, gain, outside].contains(id))
        .collect();
    assert_eq!(copies.len(), 2);
    for id in &copies {
        let node = project.graph().node(*id).unwrap();
        let original = if node.type_id == "noodle.osc.sine" {
            sine
        } else {
            gain
        };
        let moved = project.graph().node(original).unwrap().position;
        assert_eq!(node.position.x, moved.x);
        assert_eq!(node.position.y, moved.y + frame.height + 20.0);
    }
    assert_eq!(position(&h, sine), Position::default());
    // The copy of the frame is what's selected, and dragging it carries
    // the copied nodes.
    assert_eq!(
        h.state().editor.selected_frames.iter().collect::<Vec<_>>(),
        [&copy_id]
    );
    assert!(h.state().editor.selected.is_empty());

    // Dragging the copy by its title moves the copied nodes and leaves the
    // originals where they were.
    let (sine_at, gain_at) = (position(&h, sine), position(&h, gain));
    let copies_at: Vec<Position> = copies.iter().map(|&id| position(&h, id)).collect();
    let label = screen(&h, Pos2::new(copy.position.x + 30.0, copy.position.y + 8.0));
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            label,
            label + Vec2::new(10.0, 0.0),
            label + Vec2::new(10.0, 150.0),
        ],
    );
    assert_eq!(position(&h, sine), sine_at);
    assert_eq!(position(&h, gain), gain_at);
    assert_eq!(position(&h, outside), Position { x: 0.0, y: 400.0 });
    for (&id, at) in copies.iter().zip(&copies_at) {
        let now = position(&h, id);
        assert_eq!((now.x, now.y), (at.x + 10.0, at.y + 150.0));
    }
    h.state_mut().session.undo();

    // One more undo removes all of the copy.
    h.state_mut().session.undo();
    let project = h.state().session.project();
    assert_eq!(project.frames().count(), 1);
    assert_eq!(project.graph().nodes().count(), 3);
}

#[test]
fn shift_a_searches_and_adds_at_the_pointer() {
    let mut h = rig();
    let at = screen(&h, Pos2::new(120.0, 80.0));
    press(&mut h, at, Modifiers::SHIFT, Key::A);
    assert!(h.state().editor.search.is_some());
    // Typing doesn't trigger the editor's shortcuts, such as X.
    h.event(Event::Text("x gain".into()));
    h.run();
    h.event(Event::Key {
        key: Key::Backspace,
        pressed: true,
        modifiers: Modifiers::NONE,
        repeat: false,
        physical_key: None,
    });
    h.run();
    h.key_press(Key::Enter);
    h.run();
    // "x gai" still finds nothing, so Enter just closes it.
    assert!(h.state().editor.search.is_none());
    assert!(h.state().log.is_empty());

    press(&mut h, at, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("gain".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let graph = h.state().session.project().graph();
    let (id, node) = graph.nodes().next().expect("a node was added");
    assert_eq!(node.type_id, "noodle.util.gain");
    assert_eq!(node.position, Position { x: 120.0, y: 80.0 });
    assert_eq!(h.state().editor.active, Some(id));
    assert!(h.state().editor.search.is_none());
}

#[test]
fn an_automation_node_added_in_the_graph_gets_its_track_in_one_undo_step() {
    let mut h = rig();
    let before = h.state().session.project().graph().nodes().count();
    let at = screen(&h, Pos2::new(120.0, 80.0));
    press(&mut h, at, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("automation".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let project = h.state().session.project();
    let node = project
        .graph()
        .nodes()
        .find(|(_, n)| n.type_id == noodle_nodes::AUTOMATION_NODE_ID)
        .map(|(id, _)| id)
        .expect("an Automation node was added");
    let value = noodle_core::Endpoint::new(node, noodle_nodes::AUTOMATION_VALUE);
    assert!(
        project.lane_for(&value).is_some(),
        "and a lane on its value"
    );
    h.state_mut().session.undo();
    let project = h.state().session.project();
    assert_eq!(project.graph().nodes().count(), before);
    assert_eq!(project.lanes().count(), 0);
}

/// A node type whose new nodes start with a setting, as plugin nodes with
/// many parameters do.
struct StartsWithConfig;

static STARTS_WITH_CONFIG: noodle_engine::NodeInfo = noodle_engine::NodeInfo {
    id: "test.starts_with_config",
    version: 1,
    name: "Starts With Config",
    category: "Test",
};

impl noodle_engine::NodeType for StartsWithConfig {
    fn info(&self) -> &noodle_engine::NodeInfo {
        &STARTS_WITH_CONFIG
    }
    fn initial_config(&self) -> noodle_core::Config {
        noodle_core::Config::new().with("start", noodle_core::Value::Text("none".into()))
    }
    fn layout(
        &self,
        _config: &noodle_core::Config,
    ) -> Result<noodle_engine::Layout, noodle_engine::NodeError> {
        Ok(noodle_engine::Layout::realtime())
    }
    fn instantiate(
        &self,
        _setup: &noodle_engine::Setup<'_>,
    ) -> Result<noodle_engine::Instance, noodle_engine::NodeError> {
        Err(noodle_engine::NodeError::config("test stub"))
    }
}

#[test]
fn a_node_added_from_the_search_starts_with_its_types_initial_config() {
    let mut nodes = crate::session::Nodes::all();
    nodes.registry.register(StartsWithConfig);
    let mut h = rig();
    h.state_mut().session = Session::new(nodes);
    let at = screen(&h, Pos2::new(120.0, 80.0));
    press(&mut h, at, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("starts with".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let graph = h.state().session.project().graph();
    let (_, node) = graph.nodes().next().expect("a node was added");
    assert_eq!(node.type_id, "test.starts_with_config");
    assert_eq!(
        node.config.get("start"),
        Some(&noodle_core::Value::Text("none".into()))
    );
}

#[test]
fn escape_closes_the_search() {
    let mut h = rig();
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::SHIFT, Key::A);
    assert!(h.state().editor.search.is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().editor.search.is_none());
    assert!(h.state().log.is_empty());
}

#[test]
fn the_search_box_can_be_driven_with_arrows() {
    let mut h = rig();
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::SHIFT, Key::A);
    // "osc" matches Saw then Sine.
    h.event(Event::Text("osc".into()));
    h.run();
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let graph = h.state().session.project().graph();
    assert_eq!(graph.nodes().next().unwrap().1.type_id, "noodle.osc.sine");
}

/// Characters arriving one per frame, straight after the box opens, all land
/// in the box (once "sequenc" arrived as "sequend").
#[test]
fn the_search_box_keeps_every_character_typed_quickly() {
    let mut h = rig();
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::SHIFT, Key::A);
    for c in "sequencer".chars() {
        h.event(Event::Text(c.to_string()));
        h.step();
    }
    h.run();
    assert_eq!(
        h.state().editor.search.as_ref().unwrap().query(),
        "sequencer"
    );
}

#[test]
fn the_wheel_zooms_around_the_pointer_and_trackpads_pan() {
    let mut h = rig();
    let anchor = Pos2::new(400.0, 300.0);
    let under = {
        let editor = &h.state().editor;
        editor.view.on(editor.canvas).to_graph(anchor)
    };
    wheel(&mut h, anchor, MouseWheelUnit::Line, Vec2::new(0.0, 2.0));
    let editor = &h.state().editor;
    assert!(editor.view.zoom > 1.2, "{}", editor.view.zoom);
    assert!((screen(&h, under) - anchor).length() < 0.01);

    let zoom = h.state().editor.view.zoom;
    let before = screen(&h, Pos2::ZERO);
    wheel(
        &mut h,
        anchor,
        MouseWheelUnit::Point,
        Vec2::new(30.0, -20.0),
    );
    assert_eq!(h.state().editor.view.zoom, zoom);
    assert!((screen(&h, Pos2::ZERO) - (before + Vec2::new(30.0, -20.0))).length() < 0.01);
}

#[test]
fn middle_drag_pans() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    h.run();
    let before = screen(&h, Pos2::ZERO);
    // Starting on a node still pans, and doesn't move it.
    let start = title(&h, sine);
    drag(
        &mut h,
        PointerButton::Middle,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(20.0, 0.0),
            start + Vec2::new(60.0, 25.0),
        ],
    );
    assert!((screen(&h, Pos2::ZERO) - (before + Vec2::new(60.0, 25.0))).length() < 0.01);
    assert_eq!(position(&h, sine), Position::default());
    assert!(h.state().log.is_empty());
}

#[test]
fn home_fits_everything_in_view() {
    let mut h = rig();
    let far = add(&mut h, Node::new("noodle.osc.sine").at(2000.0, 1200.0));
    add(&mut h, Node::new("noodle.osc.sine").at(-1000.0, 0.0));
    h.run();
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::Home);
    let canvas = h.state().editor.canvas;
    let rect = scene(&h).node(far).unwrap().rect;
    assert!(canvas.contains(screen(&h, rect.max)));
}

#[test]
fn f_fits_everything_in_view_and_so_does_the_menu_request() {
    let mut h = rig();
    let far = add(&mut h, Node::new("noodle.osc.sine").at(2000.0, 1200.0));
    add(&mut h, Node::new("noodle.osc.sine").at(-1000.0, 0.0));
    h.run();
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::F);
    let canvas = h.state().editor.canvas;
    let rect = scene(&h).node(far).unwrap().rect;
    assert!(canvas.contains(screen(&h, rect.max)));
    // Shift+F is freeze, not fit.
    let zoom = h.state().editor.view.zoom;
    h.state_mut().editor.view = super::View::default();
    press(&mut h, p, Modifiers::SHIFT, Key::F);
    assert_eq!(h.state().editor.view, super::View::default());
    assert!(zoom < 1.0);
    // The View menu asks for the same thing.
    h.state_mut().editor.request_fit();
    h.run();
    assert!(canvas.contains(screen(&h, rect.max)));
}

#[test]
fn a_dropdown_on_a_node_opens_and_picks() {
    let mut h = rig();
    let lfo = add(&mut h, Node::new("noodle.mod.lfo").at(0.0, 0.0));
    h.run();
    h.get_by_value("Sine").click();
    h.run();
    h.get_by_label("Saw").click();
    h.run();
    assert_eq!(param(&h, lfo, "shape"), Some(2.0));
    // The list closed behind the pick.
    assert!(h.query_by_label("Square").is_none());
}

#[test]
fn a_node_with_many_ports_shows_only_its_featured_parameters() {
    let mut h = rig();
    let chorus = add(&mut h, Node::new("noodle.effect.chorus").at(0.0, 0.0));
    h.run();
    let shown = |h: &H, key: &str| {
        scene(h)
            .node(chorus)
            .unwrap()
            .port(Side::Input, key)
            .is_some()
    };
    for key in ["in", "rate", "depth", "feedback", "mix"] {
        assert!(shown(&h, key), "{key} is on the node");
    }
    assert!(!shown(&h, "delay"), "the others are left off");
    // A node with few ports shows every one.
    let gain = add(&mut h, Node::new("noodle.util.gain").at(300.0, 0.0));
    h.run();
    assert!(
        scene(&h)
            .node(gain)
            .unwrap()
            .port(Side::Input, "gain")
            .is_some()
    );
}

#[test]
fn the_dot_puts_a_parameter_on_the_node_or_takes_it_off() {
    let mut h = rig();
    let chorus = add(&mut h, Node::new("noodle.effect.chorus").at(0.0, 0.0));
    let command = |key: &str, shown| {
        Edit::Apply(Command::SetParamShown {
            node: chorus,
            key: key.into(),
            shown: Some(shown),
        })
    };
    h.state_mut()
        .session
        .edit([command("delay", true), command("rate", false)]);
    h.run();
    let shown = |h: &H, key: &str| {
        scene(h)
            .node(chorus)
            .unwrap()
            .port(Side::Input, key)
            .is_some()
    };
    assert!(shown(&h, "delay"));
    assert!(!shown(&h, "rate"));
    // Undo puts it back as it was.
    h.state_mut().session.undo();
    h.state_mut().session.undo();
    h.run();
    assert!(!shown(&h, "delay"));
    assert!(shown(&h, "rate"));
}

#[test]
fn a_hidden_parameter_keeps_its_port_while_a_wire_goes_into_it() {
    let mut h = rig();
    let lfo = add(&mut h, Node::new("noodle.mod.lfo").at(-300.0, 0.0));
    let chorus = add(&mut h, Node::new("noodle.effect.chorus").at(0.0, 0.0));
    connect(&mut h, lfo, "out", chorus, "delay");
    h.run();
    let node = scene(&h);
    assert!(
        node.node(chorus)
            .unwrap()
            .port(Side::Input, "delay")
            .is_some()
    );
    assert!(
        node.wires
            .iter()
            .any(|w| w.connection.to == Endpoint::new(chorus, "delay"))
    );
}

#[test]
fn ctrl_j_frames_the_selection_and_the_frame_carries_its_nodes() {
    let mut h = rig();
    let (sine, gain, _) = wired(&mut h);
    let outside = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 400.0));
    h.run();
    let p = title(&h, sine);
    click(&mut h, p, Modifiers::NONE);
    let p = title(&h, gain);
    click(&mut h, p, Modifiers::SHIFT);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::COMMAND, Key::J);

    let project = h.state().session.project();
    let (id, frame) = project.frames().next().expect("a frame");
    let (id, frame) = (id, frame.clone());
    assert!(frame.position.x < 0.0 && frame.position.y < 0.0);
    assert!(frame.width > 400.0 + NODE_WIDTH);
    assert_eq!(
        h.state().editor.selected_frames.iter().collect::<Vec<_>>(),
        [&id]
    );

    // Drag the frame by its title: the nodes in it come along.
    let p = empty_space(&h);
    click(&mut h, p, Modifiers::NONE);
    let label = screen(
        &h,
        Pos2::new(frame.position.x + 30.0, frame.position.y + 8.0),
    );
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            label,
            label + Vec2::new(10.0, 0.0),
            label + Vec2::new(100.0, 50.0),
        ],
    );
    assert_eq!(position(&h, sine), Position { x: 100.0, y: 50.0 });
    assert_eq!(position(&h, gain), Position { x: 500.0, y: 50.0 });
    assert_eq!(position(&h, outside), Position { x: 0.0, y: 400.0 });
    h.state_mut().session.undo();
    assert_eq!(position(&h, sine), Position::default());
}

#[test]
fn frames_resize_from_the_corner_and_rename_on_double_click() {
    let mut h = rig();
    let frame = Frame {
        label: "Frame".into(),
        position: Position { x: 0.0, y: 0.0 },
        width: 300.0,
        height: 200.0,
    };
    h.state_mut().session.edit([Edit::Apply(Command::AddFrame {
        id: FrameId(1),
        frame,
    })]);
    h.run();
    let corner = screen(&h, Pos2::new(295.0, 195.0));
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            corner,
            corner + Vec2::new(10.0, 10.0),
            corner + Vec2::new(100.0, -500.0),
        ],
    );
    let frame = h
        .state()
        .session
        .project()
        .frame(FrameId(1))
        .unwrap()
        .clone();
    assert_eq!(
        (frame.width, frame.height),
        (400.0, 60.0),
        "clamped to the minimum"
    );

    let label = screen(&h, Pos2::new(40.0, 10.0));
    double_click(&mut h, label);
    assert!(h.state().editor.rename.is_some());
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("Drums".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().editor.rename.is_none());
    assert_eq!(
        h.state().session.project().frame(FrameId(1)).unwrap().label,
        "Drums"
    );
}

#[test]
fn shift_a_can_add_a_frame_and_x_deletes_it() {
    let mut h = rig();
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("frame".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().session.project().frames().count(), 1);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::X);
    assert_eq!(h.state().session.project().frames().count(), 0);
}

#[test]
fn a_and_alt_a_select_all_and_none() {
    let mut h = rig();
    wired(&mut h);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::A);
    assert_eq!(h.state().editor.selected.len(), 2);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::ALT, Key::A);
    assert!(h.state().editor.selected.is_empty());
}

#[test]
fn problems_show_on_the_wire_they_belong_to() {
    let mut h = rig();
    let a = add(&mut h, Node::new("noodle.util.gain").at(0.0, 0.0));
    let b = add(&mut h, Node::new("noodle.util.gain").at(400.0, 0.0));
    connect(&mut h, a, "out", b, "in");
    // Closes a loop, which the compiler drops with a diagnostic on this wire.
    connect(&mut h, b, "out", a, "in");
    h.run();
    let scene = scene(&h);
    let wire = scene
        .wires
        .iter()
        .find(|w| {
            h.state()
                .session
                .diagnostics()
                .iter()
                .any(|d| d.location == noodle_engine::Location::Wire(w.connection.to.clone()))
        })
        .expect("a wire with a problem");
    let middle = super::wire::flatten(super::wire::curve(wire.from, wire.to))[12];
    h.hover_at(screen(&h, middle));
    // Tooltips wait for the pointer to rest.
    for _ in 0..60 {
        h.step();
    }
    h.run();
    assert!(h.query_by_label_contains("loop").is_some());
}

#[test]
fn problems_show_on_the_node_they_belong_to() {
    let mut h = rig();
    let node = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let unknown = add(&mut h, Node::new("no.such.type").at(0.0, 200.0));
    h.run();
    // A node with nothing wrong shows no problem.
    let p = title(&h, node);
    h.hover_at(p);
    for _ in 0..60 {
        h.step();
    }
    h.run();
    assert!(h.query_by_label_contains("unknown node type").is_none());
    for (node, text) in [(unknown, "unknown node type")] {
        let p = title(&h, node);
        h.hover_at(p);
        for _ in 0..60 {
            h.step();
        }
        h.run();
        assert!(h.query_by_label_contains(text).is_some(), "{text}");
    }
}

#[test]
fn ports_say_what_they_carry_on_hover() {
    let mut h = rig();
    let lfo = add(&mut h, Node::new("noodle.mod.lfo").at(0.0, 0.0));
    let osc = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 200.0));
    h.run();
    for (node, side, key, text) in [
        (lfo, Side::Output, "out", "Control signal"),
        (osc, Side::Output, "out", ""),
    ] {
        let p = socket(&h, node, side, key);
        h.hover_at(p);
        for _ in 0..60 {
            h.step();
        }
        h.run();
        assert_eq!(
            !text.is_empty(),
            h.query_by_label_contains("Control signal").is_some(),
            "{key}"
        );
    }
}

#[test]
fn a_parameter_port_shows_its_range_on_hover_even_when_wired() {
    let mut h = rig();
    let lfo = add(&mut h, Node::new("noodle.mod.lfo").at(0.0, 0.0));
    let osc = add(&mut h, Node::new("noodle.osc.sine").at(300.0, 0.0));
    connect(&mut h, lfo, "out", osc, "frequency");
    h.run();
    let p = socket(&h, osc, Side::Input, "frequency");
    h.hover_at(p);
    for _ in 0..60 {
        h.step();
    }
    h.run();
    assert!(h.query_by_label_contains(" to ").is_some());
}

/// Presses `button` at `start`, moves to `via`, then moves to `end` and
/// releases there in the same frame.
fn drag_ending_in_one_frame(
    h: &mut H,
    button: PointerButton,
    modifiers: Modifiers,
    start: Pos2,
    via: Pos2,
    end: Pos2,
) {
    h.event(Event::ModifiersChanged(modifiers));
    h.event(Event::PointerMoved(start));
    h.event(Event::PointerButton {
        pos: start,
        button,
        pressed: true,
        modifiers,
    });
    h.event(Event::PointerMoved(via));
    h.step();
    h.input_mut().events.extend([
        Event::PointerMoved(end),
        Event::PointerButton {
            pos: end,
            button,
            pressed: false,
            modifiers,
        },
    ]);
    h.step();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run();
}

#[test]
fn a_move_released_in_the_same_frame_lands_where_released() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    h.run();
    let start = title(&h, sine);
    drag_ending_in_one_frame(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        start,
        start + Vec2::new(20.0, 0.0),
        start + Vec2::new(70.0, 30.0),
    );
    assert_eq!(position(&h, sine), Position { x: 70.0, y: 30.0 });
    assert!(matches!(h.state().log.last(), Some(Edit::EndDrag)));
}

#[test]
fn a_cut_counts_the_last_short_movement() {
    let mut h = rig();
    let (_, gain, stroke) = wired(&mut h);
    let wire_y = stroke[1].y;
    let x = stroke[1].x;
    // The last step is too short to be sampled while dragging, but it's the
    // one that crosses the wire.
    drag_ending_in_one_frame(
        &mut h,
        PointerButton::Secondary,
        Modifiers::COMMAND,
        Pos2::new(x, wire_y - 60.0),
        Pos2::new(x, wire_y - 1.5),
        Pos2::new(x, wire_y + 1.5),
    );
    assert_eq!(source(&h, gain, "in"), None);
}

#[test]
fn zoomed_out_the_nearest_socket_wins() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let gain = add(&mut h, Node::new("noodle.util.gain").at(300.0, 0.0));
    connect(&mut h, sine, "out", gain, "in");
    h.state_mut().editor.view.zoom = 0.4;
    h.run();
    // Start exactly on `gain`, a row below the connected `in`.
    let from = socket(&h, gain, Side::Input, "gain");
    let to = socket(&h, sine, Side::Output, "out");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[from, from.lerp(to, 0.5), to],
    );
    assert_eq!(source(&h, gain, "gain"), Some(Endpoint::new(sine, "out")));
    assert_eq!(
        source(&h, gain, "in"),
        Some(Endpoint::new(sine, "out")),
        "untouched"
    );

    // And dropping exactly on `gain` connects there, not to `in`.
    let other = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 300.0));
    h.run();
    let from = socket(&h, other, Side::Output, "out");
    let to = socket(&h, gain, Side::Input, "gain");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[from, from.lerp(to, 0.5), to],
    );
    assert_eq!(source(&h, gain, "gain"), Some(Endpoint::new(other, "out")));
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(sine, "out")));
}

#[test]
fn zoomed_out_a_reroute_can_still_be_moved() {
    let mut h = rig();
    let reroute = add(&mut h, Node::new(REROUTE_ID).at(100.0, 100.0));
    h.state_mut().editor.view.zoom = 0.5;
    h.run();
    let center = screen(&h, scene(&h).node(reroute).unwrap().rect.center());
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            center,
            center + Vec2::new(10.0, 0.0),
            center + Vec2::new(20.0, 10.0),
        ],
    );
    assert_eq!(position(&h, reroute), Position { x: 140.0, y: 120.0 });
}

#[test]
fn a_node_in_front_hides_the_sockets_behind_it() {
    let mut h = rig();
    let back = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    // Drawn on top, covering the back node's output socket.
    let front = add(
        &mut h,
        Node::new("noodle.util.gain").at(NODE_WIDTH - 40.0, 10.0),
    );
    h.run();
    let hidden = socket(&h, back, Side::Output, "out");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            hidden,
            hidden + Vec2::new(10.0, 0.0),
            hidden + Vec2::new(30.0, 0.0),
        ],
    );
    assert_eq!(
        position(&h, front),
        Position {
            x: NODE_WIDTH - 10.0,
            y: 10.0
        }
    );
    assert_eq!(h.state().session.project().graph().connections().count(), 0);
}

fn param(h: &H, node: NodeId, key: &str) -> Option<f32> {
    let graph = h.state().session.project().graph();
    graph.node(node).unwrap().params.get(key).copied()
}

/// The middle of a parameter's field on its node.
fn field(h: &H, node: NodeId, key: &str) -> Pos2 {
    let scene = scene(h);
    let row = scene
        .node(node)
        .unwrap()
        .port(Side::Input, key)
        .unwrap()
        .row;
    screen(h, row.center())
}

#[test]
fn a_parameter_is_dragged_on_its_node_as_one_undo_step() {
    let mut h = rig();
    let gain = add(&mut h, Node::new("noodle.util.gain").at(0.0, 0.0));
    h.run();
    let start = field(&h, gain, "gain");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(10.0, 0.0),
            start + Vec2::new(40.0, 0.0),
        ],
    );
    let value = param(&h, gain, "gain").expect("the drag set the gain");
    assert!(value > 0.0, "dragged right, so up from 0 dB: {value}");
    // The node stayed put, and nothing else was selected.
    assert_eq!(position(&h, gain), Position { x: 0.0, y: 0.0 });
    assert!(h.state().editor.selected.is_empty());
    assert!(matches!(h.state().log.last(), Some(Edit::EndDrag)));

    h.state_mut().session.undo();
    assert_eq!(param(&h, gain, "gain"), None);
}

#[test]
fn a_wired_parameter_that_offsets_keeps_its_field() {
    let mut h = rig();
    let lfo = add(&mut h, Node::new("noodle.mod.lfo").at(0.0, 0.0));
    let gain = add(&mut h, Node::new("noodle.util.gain").at(300.0, 0.0));
    h.run();
    connect(&mut h, lfo, "out", gain, "gain");
    h.run();
    assert_eq!(h.query_all_by_label("Gain").count(), 1);
    // The field sets the base value that the wire moves.
    let start = field(&h, gain, "gain");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(10.0, 0.0),
            start + Vec2::new(40.0, 0.0),
        ],
    );
    assert!(param(&h, gain, "gain").is_some_and(|v| v > 0.0));
}

#[test]
fn a_wired_parameter_that_replaces_is_a_meter_that_cannot_be_dragged() {
    let mut h = rig();
    let lfo = add(&mut h, Node::new("noodle.mod.lfo").at(0.0, 0.0));
    let vca = add(&mut h, Node::new("noodle.util.vca").at(300.0, 0.0));
    h.run();
    connect(&mut h, lfo, "out", vca, "level");
    h.run();
    assert_eq!(h.query_all_by_label("Level").count(), 1);
    let start = field(&h, vca, "level");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(10.0, 0.0),
            start + Vec2::new(40.0, 0.0),
        ],
    );
    assert_eq!(param(&h, vca, "level"), None);
}

#[test]
fn a_wired_choice_has_no_field() {
    let mut h = rig();
    let lfo = add(&mut h, Node::new("noodle.mod.lfo").at(0.0, 0.0));
    h.run();
    // A drop-down on a node shows its choice, here the default.
    let combos = |h: &H| h.query_all_by_value("Sine").count();
    assert_eq!(combos(&h), 1);
    connect(&mut h, lfo, "out", lfo, "shape");
    h.run();
    // That wire makes a cycle, but the drop-down is gone either way.
    assert_eq!(combos(&h), 0);
}

#[test]
fn a_node_in_front_takes_the_clicks_on_the_fields_behind_it() {
    let mut h = rig();
    let back = add(&mut h, Node::new("noodle.util.gain").at(0.0, 0.0));
    h.run();
    let start = field(&h, back, "gain");
    let row = scene(&h)
        .node(back)
        .unwrap()
        .port(Side::Input, "gain")
        .unwrap()
        .row;
    // Selected, so drawn on top, with its header over the back node's field.
    let front = add(
        &mut h,
        Node::new("noodle.osc.sine").at(-20.0, row.top() - 8.0),
    );
    h.state_mut().editor.selected.insert(front);
    h.run();
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(10.0, 0.0),
            start + Vec2::new(40.0, 0.0),
        ],
    );
    assert_eq!(param(&h, back, "gain"), None);
    assert_eq!(position(&h, front).x, 20.0);
}

#[test]
fn a_field_drag_hidden_by_zooming_out_still_ends_its_undo_step() {
    let mut h = rig();
    let gain = add(&mut h, Node::new("noodle.util.gain").at(0.0, 0.0));
    h.run();
    let start = field(&h, gain, "gain");
    h.event(Event::PointerMoved(start));
    h.step();
    h.event(Event::PointerButton {
        pos: start,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for dx in [10.0, 40.0] {
        h.event(Event::PointerMoved(start + Vec2::new(dx, 0.0)));
        h.step();
    }
    assert!(param(&h, gain, "gain").is_some());
    // Too small for fields, so the dragged one disappears.
    h.state_mut().editor.view.zoom = 0.3;
    h.event(Event::PointerMoved(start + Vec2::new(50.0, 0.0)));
    h.step();
    h.event(Event::PointerButton {
        pos: start + Vec2::new(50.0, 0.0),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    assert!(matches!(h.state().log.last(), Some(Edit::EndDrag)));

    // So a node move afterwards is an undo step of its own.
    h.state_mut().editor.view.zoom = 1.0;
    h.run();
    let start = title(&h, gain);
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(20.0, 0.0),
            start + Vec2::new(40.0, 0.0),
        ],
    );
    h.state_mut().session.undo();
    assert_eq!(position(&h, gain), Position::default());
    assert!(
        param(&h, gain, "gain").is_some(),
        "only the move was undone"
    );
}

#[test]
fn middle_drag_on_a_field_pans() {
    let mut h = rig();
    let gain = add(&mut h, Node::new("noodle.util.gain").at(0.0, 0.0));
    h.run();
    let before = screen(&h, Pos2::ZERO);
    let start = field(&h, gain, "gain");
    drag(
        &mut h,
        PointerButton::Middle,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(20.0, 0.0),
            start + Vec2::new(60.0, 25.0),
        ],
    );
    assert!((screen(&h, Pos2::ZERO) - (before + Vec2::new(60.0, 25.0))).length() < 0.01);
    assert_eq!(param(&h, gain, "gain"), None);
    assert!(h.state().log.is_empty(), "{:?}", h.state().log);
}

#[test]
fn ctrl_right_drag_from_a_field_cuts() {
    let mut h = rig();
    let (_, gain, _) = wired(&mut h);
    let start = field(&h, gain, "gain");
    let rect = scene(&h).node(gain).unwrap().rect;
    let past = screen(&h, Pos2::new(rect.left() - 100.0, rect.top() + 20.0));
    drag(
        &mut h,
        PointerButton::Secondary,
        Modifiers::COMMAND,
        &[start, start.lerp(past, 0.3), start.lerp(past, 0.7), past],
    );
    assert_eq!(source(&h, gain, "in"), None);
    assert_eq!(param(&h, gain, "gain"), None);
}

#[test]
fn a_socket_sticking_out_of_a_node_in_front_beats_a_field_behind() {
    let mut h = rig();
    let back = add(&mut h, Node::new("noodle.util.gain").at(0.0, 0.0));
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 200.0));
    let front = add(
        &mut h,
        Node::new("noodle.util.gain").at(NODE_WIDTH - 7.0, 22.0),
    );
    h.state_mut().editor.selected.insert(front);
    h.run();
    let socket = socket(&h, front, Side::Input, "in");
    let start = socket - Vec2::new(4.0, 0.0);
    let field = field(&h, back, "gain");
    assert!(
        (start.y - field.y).abs() < 9.0 && start.x < field.x + NODE_WIDTH / 2.0 - 10.0,
        "the start is on the back node's field"
    );
    let to = super::tests::socket(&h, sine, Side::Output, "out");
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[start, start.lerp(to, 0.5), to],
    );
    assert_eq!(param(&h, back, "gain"), None);
    assert_eq!(source(&h, front, "in"), Some(Endpoint::new(sine, "out")));
}

#[test]
fn a_field_drag_carries_on_over_a_node_in_front() {
    let dragged = |with_front: bool| {
        let mut h = rig();
        let gain = add(
            &mut h,
            Node::new("noodle.util.gain")
                .at(0.0, 0.0)
                .with_param("gain", -60.0),
        );
        if with_front {
            // Over the right half of the field, where the drag ends.
            let front = add(&mut h, Node::new("noodle.osc.sine").at(80.0, 40.0));
            h.state_mut().editor.selected.insert(front);
        }
        h.run();
        let start = field(&h, gain, "gain") - Vec2::new(40.0, 0.0);
        let path: Vec<Pos2> = (0..=6)
            .map(|i| start + Vec2::new(i as f32 * 10.0, 0.0))
            .collect();
        drag(&mut h, PointerButton::Primary, Modifiers::NONE, &path);
        assert!(matches!(h.state().log.last(), Some(Edit::EndDrag)));
        param(&h, gain, "gain").unwrap()
    };
    let unobstructed = dragged(false);
    assert!(
        -60.0 < unobstructed && unobstructed < 24.0,
        "{unobstructed}"
    );
    assert_eq!(dragged(true), unobstructed);
}

/// Selects `ids`, then Ctrl+G; returns the new group.
fn group_selection(h: &mut H, ids: &[NodeId]) -> NodeId {
    let p = title(h, ids[0]);
    click(h, p, Modifiers::NONE);
    for &id in &ids[1..] {
        let p = title(h, id);
        click(h, p, Modifiers::SHIFT);
    }
    let p = empty_space(h);
    press(h, p, Modifiers::COMMAND, Key::G);
    let selected = &h.state().editor.selected;
    assert_eq!(selected.len(), 1, "the new group is selected");
    *selected.first().unwrap()
}

#[test]
fn ctrl_g_groups_the_selection_and_tab_goes_in_and_out() {
    let mut h = rig();
    let (sine, gain, _) = wired(&mut h);
    let group = group_selection(&mut h, &[gain]);
    h.run();

    let graph = h.state().session.project().graph();
    assert_eq!(graph.node(gain).unwrap().parent, Some(group));
    // At the top level: the sine and the group, with the sine wired to the
    // group's input.
    let top = scene(&h);
    assert!(top.node(sine).is_some() && top.node(group).is_some());
    assert!(top.node(gain).is_none());
    assert_eq!(top.wires.len(), 1);
    assert!(top.node(group).unwrap().port(Side::Input, "in1").is_some());

    // Tab goes in: the gain and its group input show, the sine doesn't.
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, Some(group));
    let inside = scene(&h);
    assert!(inside.node(gain).is_some());
    assert!(inside.node(sine).is_none());
    assert_eq!(inside.nodes.len(), 2, "the gain and the group input");
    assert_eq!(inside.wires.len(), 1);

    // Tab again goes out, with the group selected, ready to go back in.
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, None);
    assert!(h.state().editor.selected.contains(&group));
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, Some(group));
}

#[test]
fn shift_f_freezes_the_selected_group_and_shows_it_on_the_node() {
    let mut h = rig();
    // Keep the renders out of the user's own cache.
    let dir = tempfile::tempdir().unwrap();
    h.state_mut().session.use_cache_dir(dir.path().to_owned());
    let (_, gain, _) = wired(&mut h);
    // A group with nothing leaving it has no audio to freeze.
    let out = add(&mut h, Node::new(OUTPUT_ID).at(800.0, 0.0));
    connect(&mut h, gain, "out", out, "in");
    let group = group_selection(&mut h, &[gain]);
    h.run();

    let p = empty_space(&h);
    press(&mut h, p, Modifiers::SHIFT, Key::F);
    h.run();
    assert!(h.state().session.project().is_frozen(group));
    assert!(
        h.state()
            .editor
            .freeze
            .get(&group)
            .is_some_and(|b| b.frozen)
    );

    // Again: unfreezes.
    press(&mut h, p, Modifiers::SHIFT, Key::F);
    h.run();
    assert!(!h.state().session.project().is_frozen(group));
    assert!(h.state().editor.freeze.is_empty());

    // One undo step each.
    h.state_mut().session.undo();
    assert!(h.state().session.project().is_frozen(group));
}

#[test]
fn nodes_added_inside_a_group_belong_to_it() {
    let mut h = rig();
    let (_, gain, _) = wired(&mut h);
    let group = group_selection(&mut h, &[gain]);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::Tab);

    press(&mut h, p, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("group output".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();

    // The node is added empty: its ports come from wiring to its spare.
    let graph = h.state().session.project().graph();
    let (_, node) = graph
        .children(Some(group))
        .find(|(_, n)| n.type_id == noodle_core::group::GROUP_OUTPUT)
        .expect("a group output node");
    assert!(node.boundary_ports().is_empty());
    assert!(graph.group_ports(group).outputs.is_empty());
}

#[test]
fn double_clicking_a_group_enters_it_and_the_breadcrumb_leads_back() {
    let mut h = rig();
    let (_, gain, _) = wired(&mut h);
    let group = group_selection(&mut h, &[gain]);
    h.run();
    let p = title(&h, group);
    click(&mut h, p, Modifiers::NONE);
    click(&mut h, p, Modifiers::NONE);
    h.run();
    assert_eq!(h.state().editor.group, Some(group));

    h.get_by_label("Project").click();
    h.run();
    assert_eq!(h.state().editor.group, None);
    assert!(h.state().editor.selected.contains(&group));
}

#[test]
fn double_clicking_a_plain_node_asks_the_app_to_open_it() {
    let mut h = rig();
    let (_, gain, _) = wired(&mut h);
    let p = title(&h, gain);
    double_click(&mut h, p);
    assert_eq!(h.state_mut().editor.take_open_request(), Some(gain));
}

#[test]
fn double_clicking_a_group_enters_it_rather_than_asking_to_open_it() {
    let mut h = rig();
    let (_, gain, _) = wired(&mut h);
    let group = group_selection(&mut h, &[gain]);
    h.run();
    let p = title(&h, group);
    double_click(&mut h, p);
    assert_eq!(h.state().editor.group, Some(group));
    assert_eq!(h.state_mut().editor.take_open_request(), None);
}

#[test]
fn undoing_the_grouping_while_inside_goes_back_to_the_top() {
    let mut h = rig();
    let (_, gain, _) = wired(&mut h);
    let group = group_selection(&mut h, &[gain]);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, Some(group));
    h.state_mut().session.undo();
    h.run();
    assert_eq!(h.state().editor.group, None);
    assert!(scene(&h).node(gain).is_some());
}

#[test]
fn deleting_a_group_removes_what_is_inside_and_undo_brings_it_back() {
    let mut h = rig();
    let (_, gain, _) = wired(&mut h);
    let group = group_selection(&mut h, &[gain]);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::X);
    let graph = h.state().session.project().graph();
    assert!(graph.node(group).is_none() && graph.node(gain).is_none());
    h.state_mut().session.undo();
    h.run();
    let graph = h.state().session.project().graph();
    assert_eq!(graph.node(gain).unwrap().parent, Some(group));
}

/// Tab still enters and leaves a group with another widget in the window.
/// This does not prove the `tab: true` focus filter: kittest delivers Tab to
/// the editor either way, so that line needs a manual Tab press in the real
/// window.
#[test]
fn tab_enters_and_leaves_a_group_with_another_widget_present() {
    let mut h = rig_with(true);
    let (_, gain, _) = wired(&mut h);
    let group = group_selection(&mut h, &[gain]);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, Some(group), "Tab entered the group");
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, None, "and left it");
}

#[test]
fn shift_d_skips_groups_and_their_ports() {
    let mut h = rig();
    let (sine, gain, _) = wired(&mut h);
    let group = group_selection(&mut h, &[gain]);
    let before = h.state().session.project().graph().nodes().count();
    // Select the group and the sine, then duplicate.
    let p = title(&h, sine);
    click(&mut h, p, Modifiers::NONE);
    let p = title(&h, group);
    click(&mut h, p, Modifiers::SHIFT);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::SHIFT, Key::D);
    let after = h.state().session.project().graph().nodes().count();
    assert_eq!(after, before + 1, "only the sine was copied");

    // Inside, a port isn't copied either.
    let p2 = title(&h, group);
    click(&mut h, p2, Modifiers::NONE);
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, Some(group));
    press(&mut h, p, Modifiers::NONE, Key::A);
    press(&mut h, p, Modifiers::SHIFT, Key::D);
    let inside = h.state().session.project().graph().nodes().count();
    assert_eq!(inside, after + 1, "only the gain was copied");
}

#[test]
fn ctrl_j_does_nothing_inside_a_group() {
    let mut h = rig();
    let (_, gain, _) = wired(&mut h);
    group_selection(&mut h, &[gain]);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    press(&mut h, p, Modifiers::NONE, Key::A);
    press(&mut h, p, Modifiers::COMMAND, Key::J);
    assert_eq!(h.state().session.project().frames().count(), 0);
}

#[test]
fn undoing_a_nested_group_lands_in_the_group_around_it() {
    let mut h = rig();
    let (_, gain, _) = wired(&mut h);
    let outer = group_selection(&mut h, &[gain]);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, Some(outer));
    let inner = group_selection(&mut h, &[gain]);
    press(&mut h, p, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, Some(inner));
    h.state_mut().session.undo();
    h.run();
    assert_eq!(h.state().editor.group, Some(outer));
}

/// A mixer with `inputs` oscillators wired to its inputs.
fn mix_of(h: &mut H, inputs: i64) -> NodeId {
    let config = noodle_core::Config::new().with("inputs", noodle_core::Value::Int(inputs));
    let mix = add(
        h,
        Node::new("noodle.util.mix")
            .with_config(config)
            .at(0.0, 0.0),
    );
    for i in 1..=inputs {
        let src = add(h, Node::new("noodle.osc.sine").at(-600.0, 150.0 * i as f32));
        connect(h, src, "out", mix, &format!("in{i}"));
    }
    h.run();
    mix
}

/// The labels of a node's input rows, top to bottom, as screen points.
fn input_labels(h: &H, node: NodeId) -> Vec<(String, Pos2)> {
    let scene = scene(h);
    let geom = scene.node(node).unwrap();
    let mut rows: Vec<_> = geom
        .ports
        .iter()
        .filter(|p| {
            p.side == Side::Input
                && !p.in_header
                && !p.spare
                && noodle_core::spare::mixer_input_index(&p.key).is_some()
        })
        .map(|p| (p.key.clone(), p.row.center() + Vec2::new(-20.0, 0.0)))
        .collect();
    rows.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
    rows.into_iter().map(|(k, p)| (k, screen(h, p))).collect()
}

#[test]
fn dragging_a_port_label_down_its_column_reorders_it_as_one_undo_step() {
    let mut h = rig();
    let mix = mix_of(&mut h, 3);
    let before = h.state().session.project().clone();
    let rows = input_labels(&h, mix);
    let keys: Vec<_> = rows.iter().map(|r| r.0.clone()).collect();
    let (first, last) = (rows[0].1, rows[2].1);
    // Edits need the node selected first.
    click(&mut h, first, Modifiers::NONE);
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            first,
            first + Vec2::new(0.0, 10.0),
            last + Vec2::new(0.0, 8.0),
        ],
    );
    let after: Vec<_> = input_labels(&h, mix).into_iter().map(|r| r.0).collect();
    assert_eq!(after, [keys[1].clone(), keys[2].clone(), keys[0].clone()]);
    // Display only: the node hasn't moved and nothing was recompiled away.
    assert_eq!(position(&h, mix), Position { x: 0.0, y: 0.0 });
    h.state_mut().session.undo();
    assert_eq!(h.state().session.project(), &before);
    let again: Vec<_> = input_labels(&h, mix).into_iter().map(|r| r.0).collect();
    assert_eq!(again, keys);
}

#[test]
fn dragging_a_port_label_of_an_unselected_node_moves_the_node_instead() {
    let mut h = rig();
    let mix = mix_of(&mut h, 3);
    let keys: Vec<_> = input_labels(&h, mix).into_iter().map(|r| r.0).collect();
    let rows = input_labels(&h, mix);
    let (first, last) = (rows[0].1, rows[2].1);
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            first,
            first + Vec2::new(0.0, 10.0),
            last + Vec2::new(0.0, 8.0),
        ],
    );
    let after: Vec<_> = input_labels(&h, mix).into_iter().map(|r| r.0).collect();
    assert_eq!(after, keys, "ports were not reordered");
    assert_ne!(
        position(&h, mix),
        Position { x: 0.0, y: 0.0 },
        "the node moved"
    );
}

#[test]
fn dropping_a_port_where_it_was_changes_nothing() {
    let mut h = rig();
    let mix = mix_of(&mut h, 3);
    let rows = input_labels(&h, mix);
    let (a, b) = (rows[1].1, rows[1].1 + Vec2::new(0.0, 3.0));
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[a, a + Vec2::new(0.0, 2.0), b],
    );
    assert!(
        h.state()
            .log
            .iter()
            .all(|e| !matches!(e, Edit::Apply(Command::SetPortOrder { .. }))),
        "{:?}",
        h.state().log
    );
}

#[test]
fn dragging_a_port_label_does_not_move_the_node() {
    let mut h = rig();
    let mix = mix_of(&mut h, 3);
    let rows = input_labels(&h, mix);
    let start = rows[0].1;
    h.state_mut().editor.select_only([mix]);
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            start,
            start + Vec2::new(30.0, 10.0),
            start + Vec2::new(90.0, 5.0),
        ],
    );
    assert_eq!(position(&h, mix), Position { x: 0.0, y: 0.0 });
}

/// Drags `node` by its title so its middle ends up at screen point `to`.
fn drag_node_to(h: &mut H, node: NodeId, modifiers: Modifiers, to: Pos2) {
    let grab = title(h, node);
    let rect = scene(h).node(node).unwrap().rect;
    let middle = screen(h, rect.center());
    let end = grab + (to - middle);
    drag(
        h,
        PointerButton::Primary,
        modifiers,
        &[
            grab,
            grab + Vec2::new(5.0, 5.0),
            (grab + end.to_vec2()) / 2.0,
            end,
        ],
    );
}

#[test]
fn clicking_a_cable_selects_it_and_delete_removes_it_through_undo() {
    let mut h = rig();
    let (sine, gain, stroke) = wired(&mut h);
    let before = h.state().session.project().clone();
    click(&mut h, stroke[1], Modifiers::NONE);
    assert!(h.state().editor.selected_wire.is_some());
    // Clicking away lets go of it.
    let away = empty_space(&h);
    click(&mut h, away, Modifiers::NONE);
    assert!(h.state().editor.selected_wire.is_none());
    click(&mut h, stroke[1], Modifiers::NONE);
    press(&mut h, stroke[1], Modifiers::NONE, Key::Delete);
    assert_eq!(source(&h, gain, "in"), None);
    assert!(h.state().editor.selected_wire.is_none());
    h.state_mut().session.undo();
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(sine, "out")));
    assert_eq!(h.state().session.project(), &before);
}

#[test]
fn a_splice_says_what_it_did() {
    let mut h = rig();
    let (_, _, stroke) = wired(&mut h);
    let filter = add(&mut h, Node::new("noodle.util.gain").at(0.0, 300.0));
    h.run();
    drag_node_to(&mut h, filter, Modifiers::NONE, stroke[1]);
    let said = h.state_mut().editor.take_refusal().expect("a message");
    assert!(said.contains("into the wire"), "{said}");
}

#[test]
fn a_wire_dropped_on_a_node_body_says_which_port_it_landed_on() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 0.0));
    let gain = add(&mut h, Node::new("noodle.util.gain").at(300.0, 0.0));
    h.run();
    let from = socket(&h, sine, Side::Output, "out");
    let to = title(&h, gain);
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[from, from.lerp(to, 0.5), to],
    );
    assert!(source(&h, gain, "in").is_some() || source(&h, gain, "gain").is_some());
    let said = h.state_mut().editor.take_refusal().expect("a message");
    assert!(said.starts_with("Wired to"), "{said}");
}

#[test]
fn a_wire_dropped_on_a_port_that_cant_take_it_is_refused_not_moved_elsewhere() {
    let mut h = rig();
    let arp = add(&mut h, Node::new("noodle.event.arpeggiator").at(0.0, 0.0));
    let gain = add(&mut h, Node::new("noodle.util.gain").at(300.0, 0.0));
    h.run();
    let out = scene(&h)
        .node(arp)
        .unwrap()
        .ports
        .iter()
        .find(|p| p.side == Side::Output)
        .unwrap()
        .key
        .clone();
    let from = socket(&h, arp, Side::Output, &out);
    // The row of the gain's audio input, away from its socket.
    let row = scene(&h)
        .node(gain)
        .unwrap()
        .port(Side::Input, "in")
        .unwrap()
        .row;
    let to = screen(&h, row.center() + Vec2::new(30.0, 0.0));
    let before = h.state().session.project().clone();
    drag(
        &mut h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[from, from.lerp(to, 0.5), to],
    );
    assert_eq!(h.state().session.project(), &before);
    let said = h.state_mut().editor.take_refusal().expect("a message");
    assert!(said.contains("can't take that wire"), "{said}");
}

#[test]
fn adding_a_track_input_says_it_is_a_track() {
    let mut h = rig();
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("track input".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let said = h.state_mut().editor.take_refusal().expect("a message");
    assert!(said.contains("track"), "{said}");
}

#[test]
fn dropping_a_node_on_a_wire_splices_it_in_as_one_undo_step() {
    let mut h = rig();
    let (sine, gain, stroke) = wired(&mut h);
    let filter = add(&mut h, Node::new("noodle.util.gain").at(0.0, 300.0));
    h.run();
    let before = h.state().session.project().clone();
    drag_node_to(&mut h, filter, Modifiers::NONE, stroke[1]);
    assert_eq!(source(&h, filter, "in"), Some(Endpoint::new(sine, "out")));
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(filter, "out")));
    assert!(h.state().session.diagnostics().is_empty());
    h.state_mut().session.undo();
    assert_eq!(h.state().session.project(), &before);
}

#[test]
fn an_empty_group_isnt_spliced_onto_a_wire() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let (sine, gain, stroke) = wired(&mut h);
    let group = add(&mut h, Node::new(GROUP).at(0.0, 300.0));
    h.run();
    drag_node_to(&mut h, group, Modifiers::NONE, stroke[1]);
    // Only spare ports to splice through: the wire is left alone.
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(sine, "out")));
    assert_eq!(source(&h, group, "in1"), None);
}

#[test]
fn cutting_only_a_group_leaves_it_in_place() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP));
    h.state_mut().editor.select_only([group]);
    let at = empty_space(&h);
    clipboard_event(&mut h, at, Event::Cut);
    assert!(h.state().session.project().graph().node(group).is_some());
}

#[test]
fn alt_drops_a_node_on_a_wire_without_splicing() {
    let mut h = rig();
    let (sine, gain, stroke) = wired(&mut h);
    let filter = add(&mut h, Node::new("noodle.util.gain").at(0.0, 300.0));
    h.run();
    drag_node_to(&mut h, filter, Modifiers::ALT, stroke[1]);
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(sine, "out")));
    assert_eq!(source(&h, filter, "in"), None);
}

#[test]
fn a_node_with_wires_isnt_spliced() {
    let mut h = rig();
    let (sine, gain, stroke) = wired(&mut h);
    let other = add(&mut h, Node::new("noodle.osc.saw").at(0.0, 300.0));
    let filter = add(&mut h, Node::new("noodle.util.gain").at(200.0, 300.0));
    connect(&mut h, other, "out", filter, "in");
    h.run();
    drag_node_to(&mut h, filter, Modifiers::NONE, stroke[1]);
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(sine, "out")));
}

#[test]
fn a_node_with_no_matching_ports_isnt_spliced() {
    let mut h = rig();
    let (sine, gain, stroke) = wired(&mut h);
    // The output node has inputs but nothing to carry the signal on.
    let out = add(&mut h, Node::new(OUTPUT_ID).at(0.0, 300.0));
    h.run();
    drag_node_to(&mut h, out, Modifiers::NONE, stroke[1]);
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(sine, "out")));
    assert_eq!(source(&h, out, "in"), None);
}

/// Sends a copy, cut or paste event with the pointer at `at`, as the window
/// does for Ctrl/Cmd+C, X and V.
fn clipboard_event(h: &mut H, at: Pos2, event: Event) {
    h.hover_at(at);
    h.step();
    h.event(event);
    h.run();
}

#[test]
fn copy_and_paste_put_the_nodes_and_the_wires_between_them_at_the_pointer() {
    let mut h = rig();
    let (sine, gain, _) = wired(&mut h);
    let before = h.state().session.project().graph().connections().count();
    h.state_mut().editor.select_only([sine, gain]);
    let at = empty_space(&h);
    clipboard_event(&mut h, at, Event::Copy);
    // The nodes are on the system clipboard under Noodle's own type, and not
    // under the clips'.
    assert!(crate::clipboard::holds("application/x.noodle.node"));
    assert!(!crate::clipboard::holds("application/x.noodle.clip"));
    // Copying changes nothing.
    assert_eq!(
        h.state().session.project().graph().connections().count(),
        before
    );
    let before = h.state().session.project().clone();
    let target = screen(&h, Pos2::new(100.0, 400.0));
    clipboard_event(&mut h, target, Event::Paste("Noodle: 2 nodes".into()));

    let graph = h.state().session.project().graph();
    assert_eq!(graph.connections().count(), 2);
    let pasted: Vec<NodeId> = h.state().editor.selected.iter().copied().collect();
    assert_eq!(pasted.len(), 2);
    assert!(!pasted.contains(&sine) && !pasted.contains(&gain));
    // The copy of the gain is fed by the copy of the sine, not the original.
    let copy_gain = *pasted
        .iter()
        .find(|id| graph.node(**id).unwrap().type_id == "noodle.util.gain")
        .unwrap();
    let feeder = source(&h, copy_gain, "in").unwrap().node;
    assert!(pasted.contains(&feeder));
    // The top-left of the copies is at the pointer.
    let top_left = pasted
        .iter()
        .map(|id| position(&h, *id))
        .fold((f32::MAX, f32::MAX), |(x, y), p| (x.min(p.x), y.min(p.y)));
    assert!((top_left.0 - 100.0).abs() < 1.0 && (top_left.1 - 400.0).abs() < 1.0);
    h.state_mut().session.undo();
    assert_eq!(h.state().session.project(), &before);
}

#[test]
fn cut_removes_the_selection_and_paste_brings_it_back() {
    let mut h = rig();
    let (sine, gain, _) = wired(&mut h);
    h.state_mut().editor.select_only([sine]);
    let at = empty_space(&h);
    clipboard_event(&mut h, at, Event::Cut);
    assert!(h.state().session.project().graph().node(sine).is_none());
    assert!(h.state().session.project().graph().node(gain).is_some());
    clipboard_event(&mut h, at, Event::Paste("Noodle: 2 nodes".into()));
    let graph = h.state().session.project().graph();
    let sines = graph
        .nodes()
        .filter(|(_, n)| n.type_id == "noodle.osc.sine")
        .count();
    assert_eq!(sines, 1);
}

#[test]
fn paste_with_an_empty_clipboard_does_nothing() {
    let mut h = rig();
    wired(&mut h);
    let at = empty_space(&h);
    clipboard_event(&mut h, at, Event::Paste("Noodle: 2 nodes".into()));
    assert!(h.state().log.is_empty());
}

fn link(h: &mut H, from: Pos2, to: Pos2) {
    drag(
        h,
        PointerButton::Primary,
        Modifiers::NONE,
        &[
            from,
            from + Vec2::new(12.0, 6.0),
            (from + to.to_vec2()) / 2.0,
            to,
        ],
    );
}

#[test]
fn wiring_to_a_mixers_spare_input_makes_it_real_in_one_undo_step() {
    let mut h = rig();
    let mix = mix_of(&mut h, 2);
    let src = add(&mut h, Node::new("noodle.osc.saw").at(-100.0, 400.0));
    h.run();
    let before = h.state().session.project().clone();
    let spare = socket(&h, mix, Side::Input, "in3");
    let from = socket(&h, src, Side::Output, "out");
    link(&mut h, from, spare);
    assert_eq!(source(&h, mix, "in3"), Some(Endpoint::new(src, "out")));
    let node = h
        .state()
        .session
        .project()
        .graph()
        .node(mix)
        .unwrap()
        .clone();
    assert_eq!(noodle_core::spare::mixer_inputs(&node), 3);
    // And now there's a new spare after it.
    assert!(
        scene(&h)
            .node(mix)
            .unwrap()
            .port(Side::Input, "in4")
            .unwrap()
            .spare
    );
    assert!(h.state().session.diagnostics().is_empty());
    h.state_mut().session.undo();
    assert_eq!(h.state().session.project(), &before);
}

#[test]
fn wiring_into_a_groups_spare_input_adds_a_port() {
    use noodle_core::group::{GROUP, GROUP_INPUT};
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    let src = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 300.0));
    h.run();
    let before = h.state().session.project().clone();
    let spare = socket(&h, group, Side::Input, "in1");
    let from = socket(&h, src, Side::Output, "out");
    link(&mut h, from, spare);
    let graph = h.state().session.project().graph();
    let ports = graph.group_ports(group);
    assert_eq!(ports.inputs.len(), 1);
    assert_eq!(
        graph.node(ports.inputs[0].node).unwrap().type_id,
        GROUP_INPUT
    );
    assert_eq!(source(&h, group, "in1"), Some(Endpoint::new(src, "out")));
    assert!(
        scene(&h)
            .node(group)
            .unwrap()
            .port(Side::Input, "in2")
            .unwrap()
            .spare
    );
    h.state_mut().session.undo();
    assert_eq!(h.state().session.project(), &before);
}

#[test]
fn dragging_from_a_groups_spare_output_adds_a_port_too() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(0.0, 0.0));
    let gain = add(&mut h, Node::new("noodle.util.gain").at(500.0, 0.0));
    h.run();
    let from = socket(&h, group, Side::Output, "out1");
    let to = socket(&h, gain, Side::Input, "in");
    link(&mut h, from, to);
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(group, "out1")));
    let graph = h.state().session.project().graph();
    assert_eq!(graph.group_ports(group).outputs.len(), 1);
}

#[test]
fn a_spare_that_gets_no_wire_stores_nothing() {
    let mut h = rig();
    let mix = mix_of(&mut h, 2);
    let before = h.state().session.project().clone();
    let spare = socket(&h, mix, Side::Input, "in3");
    // Dropped on empty space.
    let empty = empty_space(&h);
    link(&mut h, spare, empty);
    assert_eq!(h.state().session.project(), &before);
}

/// Types `text` into the field that has the focus, replacing what was there.
fn type_text(h: &mut H, text: &str) {
    h.run();
    h.event(Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    if text.is_empty() {
        h.key_press(Key::Backspace);
    } else {
        h.event(Event::Text(text.to_owned()));
    }
    h.run();
}

/// Types `text` into the rename box and presses Enter.
fn type_name(h: &mut H, text: &str) {
    type_text(h, text);
    h.key_press(Key::Enter);
    h.run();
}

fn group_name(h: &H, group: NodeId) -> Option<String> {
    match h
        .state()
        .session
        .project()
        .graph()
        .node(group)?
        .config
        .get("name")
    {
        Some(noodle_core::Value::Text(t)) => Some(t.clone()),
        _ => None,
    }
}

#[test]
fn f2_renames_the_selected_group_and_an_empty_name_puts_the_default_back() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP));
    let p = title(&h, group);
    click(&mut h, p, Modifiers::NONE);
    let at = empty_space(&h);
    press(&mut h, at, Modifiers::NONE, Key::F2);
    assert!(h.state().editor.rename.is_some());
    type_name(&mut h, "Drums");
    assert_eq!(group_name(&h, group).as_deref(), Some("Drums"));
    assert_eq!(scene(&h).node(group).unwrap().title, "Drums");
    h.state_mut().session.undo();
    assert_eq!(group_name(&h, group), None);
    // Empty puts the default back.
    h.state_mut().session.redo();
    press(&mut h, at, Modifiers::NONE, Key::F2);
    type_name(&mut h, "");
    assert_eq!(group_name(&h, group), None);
}

#[test]
fn double_clicking_an_unselected_group_ports_label_does_not_rename_it() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    h.run();
    let row = scene(&h)
        .node(group)
        .unwrap()
        .port(Side::Input, "in1")
        .unwrap()
        .row
        .center();
    let at = screen(&h, row + Vec2::new(-20.0, 0.0));
    double_click(&mut h, at);
    assert!(h.state().editor.rename.is_none(), "needs selection first");
}

#[test]
fn double_clicking_a_group_ports_label_renames_it_and_keeps_its_wire() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    let src = add(&mut h, Node::new("noodle.osc.sine").at(-100.0, 300.0));
    h.run();
    let from = socket(&h, src, Side::Output, "out");
    let spare = socket(&h, group, Side::Input, "in1");
    link(&mut h, from, spare);
    h.run();
    let row = scene(&h)
        .node(group)
        .unwrap()
        .port(Side::Input, "in1")
        .unwrap()
        .row
        .center();
    let at = screen(&h, row + Vec2::new(-20.0, 0.0));
    h.state_mut().editor.select_only([group]);
    double_click(&mut h, at);
    assert!(h.state().editor.rename.is_some(), "the port's box opened");
    assert_eq!(h.state().editor.group, None, "and the group wasn't entered");
    type_name(&mut h, "feed");
    assert_eq!(source(&h, group, "feed"), Some(Endpoint::new(src, "out")));
    assert_eq!(source(&h, group, "in1"), None);
    assert!(h.state().session.diagnostics().is_empty());
}

#[test]
fn a_port_name_already_taken_is_refused() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP));
    for name in ["x", "y"] {
        let session = &mut h.state_mut().session;
        let id = session.new_node_id();
        let command = noodle_core::spare::add_group_port(
            session.project().graph(),
            group,
            noodle_core::spare::Side::Input,
            name,
            id,
        );
        session.edit([Edit::Apply(command.0)]);
    }
    h.run();
    let row = scene(&h)
        .node(group)
        .unwrap()
        .port(Side::Input, "x")
        .unwrap()
        .row
        .center();
    let at = screen(&h, row + Vec2::new(-20.0, 0.0));
    double_click(&mut h, at);
    type_name(&mut h, "y");
    let ports = h.state().session.project().graph().group_ports(group);
    assert!(ports.input("x").is_some() && ports.input("y").is_some());
}

#[test]
fn the_add_node_list_offers_group_input_and_output_inside_a_group() {
    use noodle_core::group::{GROUP, GROUP_INPUT, GROUP_OUTPUT};
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP));
    let p = title(&h, group);
    click(&mut h, p, Modifiers::NONE);
    let at = empty_space(&h);
    press(&mut h, at, Modifiers::NONE, Key::Tab);
    assert_eq!(h.state().editor.group, Some(group));
    for (query, kind) in [("group input", GROUP_INPUT), ("group output", GROUP_OUTPUT)] {
        press(&mut h, at, Modifiers::SHIFT, Key::A);
        h.event(Event::Text(query.into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        let graph = h.state().session.project().graph();
        assert!(
            graph.children(Some(group)).any(|(_, n)| n.type_id == kind),
            "{query} was added inside the group"
        );
    }
}

#[test]
fn a_wire_cannot_be_dropped_on_a_lanes_port() {
    use noodle_core::group::{GAIN, GROUP_OUTPUT, TRACK_INPUT, create_track};
    use noodle_core::{AutomationLane, AutomationPoint, Curve, Tick};
    let mut h = rig();
    let session = &mut h.state_mut().session;
    let (group, create) = create_track(None, Position { x: 0.0, y: 0.0 }, || session.new_node_id());
    session.edit([Edit::Apply(create)]);
    let find = |h: &H, kind: &str| {
        h.state()
            .session
            .project()
            .graph()
            .children(Some(group))
            .find(|(_, n)| n.type_id == kind)
            .map(|(id, _)| id)
            .unwrap()
    };
    let (input, output) = (find(&h, TRACK_INPUT), find(&h, GROUP_OUTPUT));
    let session = &mut h.state_mut().session;
    // A new track wires its track input's gain here; take that off so the
    // lane has the port to itself.
    session.edit([Edit::Apply(Command::Disconnect {
        input: Endpoint::new(output, noodle_core::group::control_key(GAIN, 1)),
    })]);
    let id = session.project().next_lane_id();
    let lane = AutomationLane::new(
        Endpoint::new(output, noodle_core::group::control_key(GAIN, 1)),
        vec![AutomationPoint {
            tick: Tick(0),
            value: 0.0,
            curve: Curve::Linear,
        }],
    );
    session.edit([Edit::Apply(Command::AddLane { id, lane })]);
    h.state_mut().editor.group = Some(group);
    let osc = add(
        &mut h,
        Node::new("noodle.osc.saw")
            .at(-100.0, 400.0)
            .in_group(group),
    );
    h.run();
    let key = format!("lane{}", id.0);
    let (from, to) = (
        socket(&h, osc, Side::Output, "out"),
        socket(&h, input, Side::Output, &key),
    );
    // Dragging the other way round, from a parameter input onto the lane.
    let gain_in = socket(
        &h,
        output,
        Side::Input,
        &noodle_core::group::control_key(GAIN, 1),
    );
    link(&mut h, from, to);
    link(&mut h, gain_in, to);
    let graph = h.state().session.project().graph();
    assert!(
        graph
            .connections()
            .all(|c| !c.from.port.starts_with("lane")),
        "{:?}",
        graph.connections().collect::<Vec<_>>()
    );
}

/// A scrambled chain: output, gain, sine, wired sine -> gain -> output.
fn scrambled(h: &mut H) -> (NodeId, NodeId, NodeId) {
    let output = add(h, Node::new(OUTPUT_ID).at(0.0, 300.0));
    let gain = add(h, Node::new("noodle.util.gain").at(500.0, 0.0));
    let sine = add(h, Node::new("noodle.osc.sine").at(250.0, 450.0));
    connect(h, sine, "out", gain, "in");
    connect(h, gain, "out", output, "in");
    h.run();
    (sine, gain, output)
}

#[test]
fn ctrl_l_arranges_everything_left_to_right_in_one_undo_step() {
    let mut h = rig();
    let (sine, gain, output) = scrambled(&mut h);
    let before: Vec<_> = [sine, gain, output]
        .iter()
        .map(|&n| position(&h, n))
        .collect();
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::COMMAND, Key::L);

    let (s, g, o) = (position(&h, sine), position(&h, gain), position(&h, output));
    assert!(s.x < g.x && g.x < o.x, "{s:?} {g:?} {o:?}");
    // Nodes differ in height, so they line up by their middles.
    let scene = scene(&h);
    let mid = |n| scene.node(n).unwrap().rect.center().y;
    assert!((mid(sine) - mid(gain)).abs() < 1.0 && (mid(gain) - mid(output)).abs() < 1.0);
    // Exactly one batch moved them all.
    let batches = h
        .state()
        .log
        .iter()
        .filter(|e| matches!(e, Edit::Apply(Command::Batch(c)) if c.len() == 3))
        .count();
    assert_eq!(batches, 1);
    h.state_mut().session.undo();
    let after: Vec<_> = [sine, gain, output]
        .iter()
        .map(|&n| position(&h, n))
        .collect();
    assert_eq!(before, after);
}

#[test]
fn arranging_a_selection_leaves_the_rest() {
    let mut h = rig();
    let (sine, gain, output) = scrambled(&mut h);
    let output_before = position(&h, output);
    let p = title(&h, sine);
    click(&mut h, p, Modifiers::NONE);
    let p = title(&h, gain);
    click(&mut h, p, Modifiers::SHIFT);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::COMMAND, Key::L);
    assert_eq!(position(&h, output), output_before);
    assert!(position(&h, sine).x < position(&h, gain).x);
    let scene = scene(&h);
    let mid = |n| scene.node(n).unwrap().rect.center().y;
    assert!((mid(sine) - mid(gain)).abs() < 1.0);
}

#[test]
fn arranging_leaves_frames_and_what_is_in_them_alone() {
    let mut h = rig();
    let inside = add(&mut h, Node::new("noodle.osc.sine").at(20.0, 40.0));
    let frame = h.state().session.new_frame_id();
    h.state_mut().session.edit([Edit::Apply(Command::AddFrame {
        id: frame,
        frame: Frame {
            label: "Synth".into(),
            position: Position { x: 0.0, y: 0.0 },
            width: 300.0,
            height: 300.0,
        },
    })]);
    let (sine, gain, output) = scrambled(&mut h);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::COMMAND, Key::L);
    assert_eq!(position(&h, inside), Position { x: 20.0, y: 40.0 });
    let frame_rect = egui::Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0));
    let scene = scene(&h);
    for n in [sine, gain, output] {
        assert!(!scene.node(n).unwrap().rect.intersects(frame_rect));
    }
}

#[test]
fn the_menu_request_arranges_on_the_next_frame() {
    let mut h = rig();
    let (sine, gain, output) = scrambled(&mut h);
    h.state_mut().editor.request_arrange();
    h.run();
    assert!(position(&h, sine).x < position(&h, gain).x);
    assert!(position(&h, gain).x < position(&h, output).x);
}

#[test]
fn arranging_a_tidy_graph_changes_nothing() {
    let mut h = rig();
    scrambled(&mut h);
    let p = empty_space(&h);
    press(&mut h, p, Modifiers::COMMAND, Key::L);
    let edits = h.state().log.len();
    press(&mut h, p, Modifiers::COMMAND, Key::L);
    assert_eq!(h.state().log.len(), edits);
}

fn view_request_after_double_click(type_id: &str) -> (Option<NodeId>, NodeId) {
    let mut h = rig();
    let node = add(&mut h, Node::new(type_id).at(0.0, 0.0));
    h.run();
    let at = title(&h, node);
    double_click(&mut h, at);
    (h.state_mut().editor.take_view_request(), node)
}

#[test]
fn double_clicking_a_mixer_or_scope_asks_for_its_view() {
    for type_id in ["noodle.util.mix", noodle_nodes::SCOPE_ID] {
        let (request, node) = view_request_after_double_click(type_id);
        assert_eq!(request, Some(node), "{type_id}");
    }
    // Other nodes have no view.
    assert_eq!(view_request_after_double_click("noodle.util.gain").0, None);
}

#[test]
fn cpu_labels_round_by_size_and_warn_as_the_load_grows() {
    use super::draw::cpu_label;
    use crate::theme::editor as colors;
    use noodle_engine::CpuReading;
    let at = |load: f32, peak: f32| cpu_label(CpuReading { load, peak });
    assert_eq!(at(0.0, 0.0).0, "0%");
    assert_eq!(at(0.0234, 0.0).0, "2.3%");
    assert_eq!(at(0.256, 0.3).0, "26%");
    assert_eq!(at(0.01, 0.01).1, colors::TEXT_WEAK);
    assert_eq!(at(0.2, 0.3).1, colors::CPU_MEDIUM);
    assert_eq!(at(0.6, 0.6).1, colors::CPU_HIGH);
    // A single bad block shows even when the average is low.
    assert_eq!(at(0.05, 0.95).1, colors::CPU_HIGH);
}

/// A group with one wired input, the node wired into it, and the group input
/// node inside it.
fn group_with_wired_input(h: &mut H) -> (NodeId, NodeId, NodeId) {
    use noodle_core::group::{GROUP, GROUP_INPUT};
    let group = add(h, Node::new(GROUP).at(400.0, 0.0));
    let src = add(h, Node::new("noodle.osc.sine").at(-100.0, 300.0));
    h.run();
    let from = socket(h, src, Side::Output, "out");
    let spare = socket(h, group, Side::Input, "in1");
    link(h, from, spare);
    h.run();
    let input = h
        .state()
        .session
        .project()
        .graph()
        .children(Some(group))
        .find(|(_, n)| n.type_id == GROUP_INPUT)
        .map(|(id, _)| id)
        .unwrap();
    (group, input, src)
}

fn boundary_name(h: &H, node: NodeId) -> Option<String> {
    let graph = h.state().session.project().graph();
    let (_, name) = graph.node(node)?.boundary_ports().into_iter().next()?;
    Some(name)
}

#[test]
fn a_group_input_name_follows_the_group_port_both_ways() {
    let mut h = rig();
    let (group, input, src) = group_with_wired_input(&mut h);
    // Outside: double-click the group's port row and type a new name.
    let row = scene(&h)
        .node(group)
        .unwrap()
        .port(Side::Input, "in1")
        .unwrap()
        .row
        .center();
    let at = screen(&h, row + Vec2::new(-20.0, 0.0));
    h.state_mut().editor.select_only([group]);
    double_click(&mut h, at);
    type_name(&mut h, "feed");
    assert_eq!(boundary_name(&h, input).as_deref(), Some("feed"));
    assert_eq!(source(&h, group, "feed"), Some(Endpoint::new(src, "out")));

    // Inside: F2 on the group input renames the port outside too.
    h.state_mut().editor.enter(Some(group), None);
    h.run();
    let at = title(&h, input);
    click(&mut h, at, Modifiers::NONE);
    press(&mut h, at, Modifiers::NONE, Key::F2);
    type_name(&mut h, "inside");
    assert_eq!(boundary_name(&h, input).as_deref(), Some("inside"));
    h.state_mut().editor.enter(None, None);
    h.run();
    assert!(
        h.state()
            .session
            .project()
            .graph()
            .group_ports(group)
            .input("inside")
            .is_some()
    );
    assert!(h.state().session.diagnostics().is_empty());
}

#[test]
fn double_clicking_a_group_inputs_own_port_row_renames_it_in_place() {
    let mut h = rig();
    let (group, input, _) = group_with_wired_input(&mut h);
    h.state_mut().editor.enter(Some(group), None);
    h.run();
    let row = scene(&h)
        .node(input)
        .unwrap()
        .port(Side::Output, "p1")
        .unwrap()
        .row
        .center();
    let at = screen(&h, row + Vec2::new(40.0, 0.0));
    h.state_mut().editor.select_only([input]);
    double_click(&mut h, at);
    let rename = h
        .state()
        .editor
        .rename
        .as_ref()
        .expect("the port's box opened");
    assert!(matches!(rename.target, super::RenameTarget::Port { .. }));
    type_name(&mut h, "kick");
    assert_eq!(boundary_name(&h, input).as_deref(), Some("kick"));
    assert!(h.state().session.diagnostics().is_empty());
}

/// A group with an input node and an output node inside it, each with no
/// ports yet, and the editor inside the group, with a gain to wire up.
fn inside_a_group(h: &mut H) -> (NodeId, NodeId, NodeId, NodeId) {
    use noodle_core::group::{GROUP, GROUP_INPUT, GROUP_OUTPUT, ports_config};
    let group = add(h, Node::new(GROUP));
    let input = add(
        h,
        Node::new(GROUP_INPUT)
            .with_config(ports_config(&[]))
            .at(0.0, 0.0)
            .in_group(group),
    );
    let output = add(
        h,
        Node::new(GROUP_OUTPUT)
            .with_config(ports_config(&[]))
            .at(700.0, 0.0)
            .in_group(group),
    );
    let gain = add(
        h,
        Node::new("noodle.util.gain").at(350.0, 0.0).in_group(group),
    );
    h.state_mut().editor.enter(Some(group), None);
    h.run();
    (group, input, output, gain)
}

#[test]
fn wiring_from_a_group_inputs_spare_adds_a_port_to_that_node() {
    let mut h = rig();
    let (group, input, output, gain) = inside_a_group(&mut h);
    let before = h.state().session.project().clone();

    // The spare is named for the next free input, and there is one node.
    let spare = scene(&h)
        .node(input)
        .unwrap()
        .port(Side::Output, "p1")
        .unwrap()
        .clone();
    assert!(spare.spare);
    assert_eq!(spare.name, "in1");
    let from = socket(&h, input, Side::Output, "p1");
    let to = socket(&h, gain, Side::Input, "in");
    link(&mut h, from, to);
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(input, "p1")));

    // A second port goes on the same node, and the outputs on theirs.
    let to_output = socket(&h, output, Side::Input, "p1");
    let from_gain = socket(&h, gain, Side::Output, "out");
    link(&mut h, from_gain, to_output);
    let graph = h.state().session.project().graph();
    let ports = graph.group_ports(group);
    assert_eq!(
        ports
            .inputs
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["in1"]
    );
    assert_eq!(
        ports
            .outputs
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["out1"]
    );
    assert_eq!(
        graph
            .children(Some(group))
            .filter(|(_, n)| !n.boundary_ports().is_empty())
            .count(),
        2
    );
    let spare_after = scene(&h)
        .node(input)
        .unwrap()
        .port(Side::Output, "p2")
        .unwrap()
        .spare;
    assert!(spare_after, "a new spare follows the new port");
    assert!(h.state().session.diagnostics().is_empty());
    // Both wires and both ports undo together with their steps.
    h.state_mut().session.undo();
    h.state_mut().session.undo();
    assert_eq!(h.state().session.project(), &before);
}

#[test]
fn a_second_group_input_from_the_add_list_selects_the_one_there() {
    use noodle_core::group::GROUP_INPUT;
    let mut h = rig();
    let (group, input, _, _) = inside_a_group(&mut h);
    let at = empty_space(&h);
    press(&mut h, at, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("group input".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let graph = h.state().session.project().graph();
    assert_eq!(
        graph
            .children(Some(group))
            .filter(|(_, n)| n.type_id == GROUP_INPUT)
            .count(),
        1
    );
    assert!(h.state().editor.selected.contains(&input));
}

#[test]
fn right_clicking_a_group_port_removes_just_that_port() {
    let mut h = rig();
    let (group, input, _, gain) = inside_a_group(&mut h);
    // Two inputs, both wired.
    let b = socket(&h, input, Side::Output, "p1");
    let to = socket(&h, gain, Side::Input, "in");
    link(&mut h, b, to);
    h.run();
    let second = socket(&h, input, Side::Output, "p2");
    let level = socket(&h, gain, Side::Input, "gain");
    link(&mut h, second, level);
    h.run();
    assert_eq!(
        h.state()
            .session
            .project()
            .graph()
            .group_ports(group)
            .inputs
            .len(),
        2
    );

    // Right-click the first port's row, and take the menu item.
    let row = scene(&h)
        .node(input)
        .unwrap()
        .port(Side::Output, "p1")
        .unwrap()
        .row
        .center();
    let at = screen(&h, row + Vec2::new(40.0, 0.0));
    crate::testkit::click_with(&mut h, PointerButton::Secondary, Modifiers::NONE, at);
    h.run();
    h.get_by_label_contains("Remove port").click();
    h.run();

    let graph = h.state().session.project().graph();
    let names: Vec<_> = graph
        .group_ports(group)
        .inputs
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["in2"]);
    assert_eq!(source(&h, gain, "in"), None, "its wire went with it");
    assert_eq!(
        source(&h, gain, "gain"),
        Some(Endpoint::new(input, "p2")),
        "the other port keeps its wire"
    );
    h.state_mut().session.undo();
    let graph = h.state().session.project().graph();
    assert_eq!(graph.group_ports(group).inputs.len(), 2);
    assert_eq!(source(&h, gain, "in"), Some(Endpoint::new(input, "p1")));
}

#[test]
fn the_add_menu_lists_library_groups_and_adds_an_unlinked_copy() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let at = screen(&h, Pos2::new(120.0, 80.0));
    press(&mut h, at, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("kick".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let graph = h.state().session.project().graph();
    let (group, node) = graph
        .nodes()
        .find(|(_, n)| n.type_id == GROUP)
        .expect("the group was added");
    assert_eq!(node.template.as_deref(), Some("system:template:kick"));
    assert_eq!(node.position, Position { x: 120.0, y: 80.0 });
    assert!(node.parent.is_none());
    assert!(graph.descendants(group).len() > 4, "its contents came too");
    assert!(graph.group_ports(group).input("gate").is_some());
    assert_eq!(h.state().editor.active, Some(group));
    // One undo step takes it all away.
    h.state_mut().session.undo();
    assert_eq!(h.state().session.project().graph().nodes().count(), 0);
}

#[test]
fn the_add_menu_searches_the_groups_section() {
    let mut h = rig();
    let at = screen(&h, Pos2::new(120.0, 80.0));
    press(&mut h, at, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("groups".into()));
    h.run();
    h.get_by_label("Subtractive Voice  ·  Groups");
    h.get_by_label("Mono Synth  ·  Groups");
    // The hidden track template is not offered.
    h.event(Event::Text(" track".into()));
    h.run();
    assert!(h.query_by_label("Track  ·  Groups").is_none());
}

/// The canvas's context menu, which is where a group's menu lives.
fn canvas_menu() -> egui::Id {
    super::canvas_id().with("popup")
}

/// Right-clicks a group's title, which opens its menu.
fn open_group_menu(h: &mut H, group: NodeId) {
    let p = title(h, group);
    crate::testkit::click_with(h, PointerButton::Secondary, Modifiers::NONE, p);
    h.run();
}

#[test]
fn right_clicking_a_group_opens_the_canvass_context_menu() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    h.run();
    open_group_menu(&mut h, group);
    // The group's menu is the canvas's own context menu, not a second popup.
    assert!(
        egui::Popup::is_id_open(&h.ctx, canvas_menu()),
        "the canvas's context menu is open"
    );
    h.get_by_label("Save group to library...");
    // The group came from no template, and has no ports to spare.
    assert!(h.query_by_label_contains("Update from").is_none());
    assert!(h.query_by_label("Remove unused ports").is_none());
}

#[test]
fn the_name_being_typed_is_for_the_group_the_menu_is_about() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let one = add(&mut h, Node::new(GROUP).at(100.0, 0.0));
    let two = add(&mut h, Node::new(GROUP).at(600.0, 0.0));
    h.run();
    open_group_menu(&mut h, one);
    h.get_by_label("Save group to library...").click();
    h.run();
    h.get_by_label("Name in the library");
    // Right-clicking another group starts that group's menu afresh.
    open_group_menu(&mut h, two);
    h.get_by_label("Save group to library...");
    assert!(h.query_by_label("Name in the library").is_none());
}

#[test]
fn right_clicking_a_group_saves_it_to_the_user_library() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    h.run();
    open_group_menu(&mut h, group);
    h.get_by_label("Save group to library...").click();
    h.run();
    // The menu asks for the name now, in the same menu.
    h.get_by_label("Name in the library");
    assert!(h.query_by_label("Save group to library...").is_none());
    type_text(&mut h, "My Group");
    h.get_by_label("Save").click();
    h.run();
    let library = h.state().session.library();
    let (id, template) = library
        .templates()
        .find(|(id, _)| id.starts_with("user:"))
        .expect("a user template");
    assert_eq!(id, "user:template:my-group");
    assert_eq!(template.name, "My Group");
    assert!(h.state().editor.group_menu.is_none(), "the menu closed");
    // Saving doesn't touch the project.
    assert!(h.state().session.can_undo());
    h.state_mut().session.undo();
    assert!(!h.state().session.can_undo());
}

#[test]
fn enter_saves_the_groups_name_in_the_library() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    h.run();
    open_group_menu(&mut h, group);
    h.get_by_label("Save group to library...").click();
    h.run();
    type_name(&mut h, "Entered");
    let library = h.state().session.library();
    let (_, template) = library
        .templates()
        .find(|(id, _)| id.starts_with("user:"))
        .expect("a user template");
    assert_eq!(template.name, "Entered");
}

#[test]
fn a_group_with_unused_ports_offers_to_remove_them() {
    use noodle_core::group::{GROUP, GROUP_OUTPUT, ports_config};
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    add(
        &mut h,
        Node::new(GROUP_OUTPUT)
            .with_config(ports_config(&[(1, "out1".into())]))
            .at(700.0, 0.0)
            .in_group(group),
    );
    h.run();
    open_group_menu(&mut h, group);
    h.get_by_label("Remove unused ports").click();
    h.run();
    let graph = h.state().session.project().graph();
    assert!(
        graph.group_ports(group).outputs.is_empty(),
        "the unused port went"
    );
}

#[test]
fn the_group_menu_closes_on_a_click_outside_it() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    h.run();
    open_group_menu(&mut h, group);
    h.get_by_label("Save group to library...");
    let empty = empty_space(&h);
    click(&mut h, empty, Modifiers::NONE);
    h.run();
    assert!(
        !egui::Popup::is_id_open(&h.ctx, canvas_menu()),
        "the menu closed"
    );
    assert!(h.state().editor.group_menu.is_none(), "it forgot the group");
    assert!(h.query_by_label("Save group to library...").is_none());
}

#[test]
fn the_group_menu_closes_on_escape() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    h.run();
    open_group_menu(&mut h, group);
    h.get_by_label("Save group to library...");
    h.key_press(Key::Escape);
    h.run();
    assert!(
        !egui::Popup::is_id_open(&h.ctx, canvas_menu()),
        "the menu closed"
    );
    h.run();
    assert!(h.state().editor.group_menu.is_none(), "it forgot the group");
    assert!(h.query_by_label("Save group to library...").is_none());
}

#[test]
fn right_clicking_a_group_made_from_a_template_updates_it_from_the_template() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let at = screen(&h, Pos2::new(120.0, 80.0));
    press(&mut h, at, Modifiers::SHIFT, Key::A);
    h.event(Event::Text("kick".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let graph = h.state().session.project().graph();
    let group = graph
        .nodes()
        .find(|(_, n)| n.type_id == GROUP)
        .map(|(id, _)| id)
        .expect("the group was added");
    // A parameter inside, edited away from the template's value.
    let (inner, key, original) = graph
        .descendants(group)
        .into_iter()
        .find_map(|id| {
            let (key, value) = graph.node(id)?.params.iter().next()?;
            Some((id, key.clone(), *value))
        })
        .expect("the kick has parameters");
    h.state_mut().session.edit([Edit::Apply(Command::SetParam {
        node: inner,
        key: key.clone(),
        value: Some(original + 1.0),
    })]);
    h.run();
    let p = title(&h, group);
    crate::testkit::click_with(&mut h, PointerButton::Secondary, Modifiers::NONE, p);
    h.run();
    h.get_by_label("Update from Kick").click();
    h.run();
    let graph = h.state().session.project().graph();
    let value = |graph: &noodle_core::Graph| {
        let inner = graph
            .descendants(group)
            .into_iter()
            .find(|&id| graph.node(id).is_some_and(|n| n.params.contains_key(&key)))
            .unwrap();
        graph.node(inner).unwrap().params[&key]
    };
    assert_eq!(value(graph), original, "back to the template's value");
    assert!(h.state().editor.group_menu.is_none(), "the menu closed");
    // One undo step puts the edit back.
    h.state_mut().session.undo();
    assert_eq!(value(h.state().session.project().graph()), original + 1.0);
}

#[test]
fn a_group_with_no_template_has_no_update_item() {
    use noodle_core::group::GROUP;
    let mut h = rig();
    let group = add(&mut h, Node::new(GROUP).at(400.0, 0.0));
    h.run();
    let p = title(&h, group);
    crate::testkit::click_with(&mut h, PointerButton::Secondary, Modifiers::NONE, p);
    h.run();
    h.get_by_label("Save group to library...");
    assert!(h.query_by_label_contains("Update from").is_none());
}

#[test]
fn the_scene_is_built_again_only_when_the_project_changes() {
    let mut h = rig();
    let sine = add(&mut h, Node::new("noodle.osc.sine"));
    h.run();
    let cached = |h: &H| h.state().editor.scene_cache.as_ref().unwrap().1.clone();
    let first = cached(&h);
    h.run();
    h.run();
    assert!(
        std::sync::Arc::ptr_eq(&first, &cached(&h)),
        "no edit, so the same scene"
    );
    h.state_mut().session.edit([Edit::Apply(Command::SetParam {
        node: sine,
        key: "frequency".into(),
        value: Some(880.0),
    })]);
    h.run();
    assert!(
        !std::sync::Arc::ptr_eq(&first, &cached(&h)),
        "an edit builds it again"
    );
}

// --- Pickers (Random Select and Selector) take the type of their first wire ---

/// The picker node types, and the parameters that wait for a type.
const PICKERS: [(&str, &[&str]); 2] = [
    (
        noodle_nodes::RANDOM_SELECT_ID,
        &["avoid_repeat", "switch", "seed"],
    ),
    (noodle_nodes::SELECTOR_ID, &["switch"]),
];

fn port_of(h: &H, node: NodeId, side: Side, key: &str) -> Option<crate::editor::layout::PortGeom> {
    scene(h).node(node).unwrap().port(side, key).cloned()
}

fn kind_config(h: &H, node: NodeId) -> noodle_core::Value {
    h.state()
        .session
        .project()
        .graph()
        .node(node)
        .unwrap()
        .config
        .get("kind")
        .cloned()
        .unwrap_or(noodle_core::Value::Int(0))
}

/// The type-specific input Random Select has and Selector doesn't.
fn always_port(type_id: &str) -> &'static str {
    if type_id == noodle_nodes::RANDOM_SELECT_ID {
        "trigger"
    } else {
        "which"
    }
}

#[test]
fn a_picker_has_no_type_until_something_is_wired() {
    for (type_id, hidden) in PICKERS {
        let mut h = rig();
        let node = add(&mut h, Node::new(type_id).at(300.0, 0.0));
        h.run();
        let input = port_of(&h, node, Side::Input, "in1").unwrap();
        assert!(input.spare, "{type_id}: the input waits for a wire");
        assert_eq!(input.kind, crate::editor::layout::PortKind::Any);
        assert_eq!(
            port_of(&h, node, Side::Output, "out").unwrap().kind,
            crate::editor::layout::PortKind::Any
        );
        // The parameters that depend on the type are not shown yet.
        for key in hidden {
            assert!(
                port_of(&h, node, Side::Input, key).is_none(),
                "{type_id}: {key}"
            );
        }
        assert!(
            port_of(&h, node, Side::Input, always_port(type_id)).is_some(),
            "{type_id}: {}",
            always_port(type_id)
        );
    }
}

#[test]
fn the_first_wire_sets_the_type_in_the_same_undo_step_and_shows_its_parameters() {
    for (type_id, hidden) in PICKERS {
        let mut h = rig();
        let key = add(&mut h, Node::new(noodle_nodes::KEY_ID).at(0.0, 0.0));
        let node = add(&mut h, Node::new(type_id).at(300.0, 0.0));
        h.run();
        let before = h.state().session.project().clone();
        let from = socket(&h, key, Side::Output, "out");
        let to = socket(&h, node, Side::Input, "in1");
        link(&mut h, from, to);
        assert_eq!(source(&h, node, "in1"), Some(Endpoint::new(key, "out")));
        assert_eq!(
            kind_config(&h, node),
            noodle_core::Value::Int(1),
            "{type_id}"
        );
        let input = port_of(&h, node, Side::Input, "in1").unwrap();
        assert_eq!(input.kind, crate::editor::layout::PortKind::Event);
        assert!(!input.spare);
        for key in hidden {
            assert!(
                port_of(&h, node, Side::Input, key).is_some(),
                "{type_id}: {key}"
            );
        }
        assert!(
            port_of(&h, node, Side::Input, always_port(type_id)).is_some(),
            "{type_id}: {}",
            always_port(type_id)
        );
        assert_eq!(
            port_of(&h, node, Side::Output, "out").unwrap().kind,
            crate::editor::layout::PortKind::Event
        );
        h.state_mut().session.undo();
        assert_eq!(
            h.state().session.project(),
            &before,
            "{type_id}: one undo takes both"
        );
    }
}

#[test]
fn a_signal_first_makes_it_a_signal_picker() {
    for (type_id, _) in PICKERS {
        let mut h = rig();
        let saw = add(&mut h, Node::new("noodle.osc.saw").at(0.0, 0.0));
        let node = add(&mut h, Node::new(type_id).at(300.0, 0.0));
        h.run();
        let from = socket(&h, saw, Side::Output, "out");
        let to = socket(&h, node, Side::Input, "in1");
        link(&mut h, from, to);
        assert_eq!(
            kind_config(&h, node),
            noodle_core::Value::Int(0),
            "{type_id}"
        );
        assert_eq!(
            port_of(&h, node, Side::Output, "out").unwrap().kind,
            crate::editor::layout::PortKind::Audio
        );
    }
}

#[test]
fn another_type_is_refused_once_one_is_wired() {
    for (type_id, _) in PICKERS {
        let mut h = rig();
        let key = add(&mut h, Node::new(noodle_nodes::KEY_ID).at(0.0, 0.0));
        let saw = add(&mut h, Node::new("noodle.osc.saw").at(0.0, 200.0));
        let node = add(&mut h, Node::new(type_id).at(300.0, 0.0));
        h.run();
        let from = socket(&h, key, Side::Output, "out");
        let to = socket(&h, node, Side::Input, "in1");
        link(&mut h, from, to);
        let from = socket(&h, saw, Side::Output, "out");
        let to = socket(&h, node, Side::Input, "in2");
        link(&mut h, from, to);
        assert_eq!(
            source(&h, node, "in2"),
            None,
            "{type_id}: signals can't join notes"
        );
        assert_eq!(
            kind_config(&h, node),
            noodle_core::Value::Int(1),
            "{type_id}"
        );
    }
}

#[test]
fn a_spectral_wire_makes_it_a_spectral_picker() {
    for (type_id, _) in PICKERS {
        let mut h = rig();
        let analyze = add(&mut h, Node::new(noodle_nodes::ANALYZE_ID).at(0.0, 0.0));
        let node = add(&mut h, Node::new(type_id).at(300.0, 0.0));
        h.run();
        let from = socket(&h, analyze, Side::Output, "spectrum");
        let to = socket(&h, node, Side::Input, "in1");
        link(&mut h, from, to);
        assert_eq!(
            source(&h, node, "in1"),
            Some(Endpoint::new(analyze, "spectrum"))
        );
        assert_eq!(
            kind_config(&h, node),
            noodle_core::Value::Int(3),
            "{type_id}"
        );
        assert_eq!(
            port_of(&h, node, Side::Output, "out").unwrap().kind,
            crate::editor::layout::PortKind::Spectral
        );
        // Spectra have no held notes to finish or cut.
        assert!(
            port_of(&h, node, Side::Input, "switch").is_none(),
            "{type_id}"
        );
    }
}

#[test]
fn a_sample_wire_makes_it_a_sample_picker_and_hides_the_pick() {
    for (type_id, _) in PICKERS {
        let mut h = rig();
        let sample = add(
            &mut h,
            Node::new(noodle_nodes::SAMPLE_INPUT_ID).at(0.0, 0.0),
        );
        let node = add(&mut h, Node::new(type_id).at(300.0, 0.0));
        h.run();
        let from = socket(&h, sample, Side::Output, "sample");
        let to = socket(&h, node, Side::Input, "in1");
        link(&mut h, from, to);
        assert_eq!(
            source(&h, node, "in1"),
            Some(Endpoint::new(sample, "sample"))
        );
        assert_eq!(
            kind_config(&h, node),
            noodle_core::Value::Int(2),
            "{type_id}"
        );
        assert_eq!(
            port_of(&h, node, Side::Output, "out").unwrap().kind,
            crate::editor::layout::PortKind::Sample
        );
        // The signal the compiler wires to the Sampler isn't drawn.
        assert!(
            port_of(&h, node, Side::Output, "choice").is_none(),
            "{type_id}"
        );
    }
}

#[test]
fn the_inputs_grow_with_the_wires_and_the_type_goes_when_the_last_wire_does() {
    for (type_id, _) in PICKERS {
        let mut h = rig();
        let a = add(&mut h, Node::new("noodle.osc.saw").at(0.0, 0.0));
        let b = add(&mut h, Node::new("noodle.osc.sine").at(0.0, 200.0));
        let node = add(&mut h, Node::new(type_id).at(300.0, 0.0));
        h.run();
        for (n, src) in [(1, a), (2, b)] {
            let from = socket(&h, src, Side::Output, "out");
            let to = socket(&h, node, Side::Input, &format!("in{n}"));
            link(&mut h, from, to);
        }
        let node_config = h
            .state()
            .session
            .project()
            .graph()
            .node(node)
            .unwrap()
            .clone();
        assert_eq!(
            node_config.config.get("inputs"),
            None,
            "{type_id}: two is the default"
        );
        assert!(
            port_of(&h, node, Side::Input, "in3").unwrap().spare,
            "{type_id}: a spare after the last"
        );
        // A third wire raises the count.
        let c = add(&mut h, Node::new("noodle.osc.square").at(0.0, 400.0));
        h.run();
        let from = socket(&h, c, Side::Output, "out");
        let to = socket(&h, node, Side::Input, "in3");
        link(&mut h, from, to);
        let node_config = h
            .state()
            .session
            .project()
            .graph()
            .node(node)
            .unwrap()
            .clone();
        assert_eq!(
            node_config.config.get("inputs"),
            Some(&noodle_core::Value::Int(3)),
            "{type_id}"
        );

        // Take every wire off: it is untyped again.
        for n in 1..=3 {
            h.state_mut()
                .session
                .edit([Edit::Apply(Command::Disconnect {
                    input: Endpoint::new(node, format!("in{n}")),
                })]);
        }
        h.run();
        let input = port_of(&h, node, Side::Input, "in1").unwrap();
        assert_eq!(
            input.kind,
            crate::editor::layout::PortKind::Any,
            "{type_id}"
        );
        assert!(
            port_of(&h, node, Side::Input, "switch").is_none(),
            "{type_id}"
        );
    }
}

/// A Drum Rack added from the library, in a session.
fn session_with_rack() -> (Session, NodeId) {
    let mut session = Session::new(crate::session::Nodes::all());
    let (id, template) = session
        .library()
        .templates()
        .find(|(_, t)| t.name == "Drum Rack")
        .map(|(id, t)| (id.to_string(), t.clone()))
        .expect("the library has a Drum Rack");
    let mut next = session.new_node_id().0;
    let mut ids = || {
        next += 1;
        NodeId(next - 1)
    };
    let (rack, add) = template.instantiate(&id, None, Position { x: 0.0, y: 0.0 }, &mut ids);
    session.edit([Edit::Apply(add)]);
    (session, rack)
}

fn pad_named(session: &Session, rack: NodeId, name: &str) -> NodeId {
    let graph = session.project().graph();
    graph
        .children(Some(rack))
        .find(|(id, _)| super::layout::group_title(graph, *id) == name)
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no pad named {name}"))
}

#[test]
fn the_drum_rack_has_a_named_pad_for_each_drum_and_a_sample_dropped_on_it_reaches_its_sampler() {
    let (session, rack) = session_with_rack();
    let graph = session.project().graph();
    for name in [
        "Kick",
        "Snare",
        "Closed Hat",
        "Open Hat",
        "Clap",
        "Low Tom",
        "High Tom",
        "Crash",
    ] {
        let pad = pad_named(&session, rack, name);
        let sampler = super::pad_sampler(graph, pad).expect("a pad has a Sampler");
        assert_eq!(graph.node(sampler).unwrap().parent, Some(pad));
        assert_eq!(super::pad_sampler(graph, sampler), Some(sampler));
    }
    // The rack itself holds many Samplers one level down, so it isn't a pad.
    assert_eq!(super::pad_sampler(graph, rack), None);
}

#[test]
fn a_drum_pad_takes_a_sample_and_a_take_and_plays_the_picked_slot() {
    let (session, rack) = session_with_rack();
    let graph = session.project().graph();
    let pad = pad_named(&session, rack, "Kick");
    let sampler = super::pad_sampler(graph, pad).unwrap();
    for port in ["sample", "rr_pick"] {
        let source = graph
            .source(&noodle_core::Endpoint::new(sampler, port))
            .unwrap_or_else(|| panic!("the pad's {port} is wired from a group input"));
        assert_eq!(graph.node(source.node).unwrap().parent, Some(pad));
    }
    let node = graph.node(sampler).unwrap();
    assert_eq!(node.params.get("rr_mode").copied(), Some(3.0), "Fixed");
}

#[test]
fn any_node_can_be_renamed_and_the_name_goes_back_to_the_default_when_cleared() {
    let (mut session, rack) = session_with_rack();
    let pad = pad_named(&session, rack, "Kick");
    let sampler = super::pad_sampler(session.project().graph(), pad).unwrap();
    let edit = super::rename_edit(
        session.project(),
        super::RenameTarget::Group(sampler),
        "Boom".into(),
    )
    .expect("a new name is an edit");
    session.edit([edit]);
    let graph = session.project().graph();
    assert_eq!(super::layout::node_name(graph, sampler), "Boom");
    // The same name again changes nothing.
    assert!(
        super::rename_edit(
            session.project(),
            super::RenameTarget::Group(sampler),
            "Boom".into()
        )
        .is_none()
    );
    let clear = super::rename_edit(
        session.project(),
        super::RenameTarget::Group(sampler),
        String::new(),
    )
    .expect("clearing the name is an edit");
    session.edit([clear]);
    assert_eq!(
        super::layout::node_name(session.project().graph(), sampler),
        ""
    );
}

#[test]
fn live_meters_ask_egui_for_a_whole_meter_frame() {
    // egui takes its predicted frame time off a repaint delay. The delay it
    // hands the backend must still be a whole meter frame, or the 30 fps cap
    // becomes ~50 fps (it once did).
    use std::sync::{Arc, Mutex};
    let ctx = egui::Context::default();
    let asked = Arc::new(Mutex::new(None));
    let seen = asked.clone();
    ctx.set_request_repaint_callback(move |info| {
        *seen.lock().unwrap() = Some(info.delay);
    });
    // A new context asks for a few frames of its own while it settles.
    for _ in 0..3 {
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
    }
    *asked.lock().unwrap() = None;
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        super::repaint_within(ui.ctx(), super::body::METER_FRAME);
    });
    out.textures_delta.clear();
    let delay = asked.lock().unwrap().expect("a repaint was asked for");
    let frame = std::time::Duration::from_secs_f32(super::body::METER_FRAME);
    assert!(
        delay + std::time::Duration::from_micros(500) >= frame,
        "the backend is asked to wait {delay:?}, less than a meter frame ({frame:?})"
    );
}
