//! Where a source's secret is kept: the token or password of a self-hosted
//! source.
//!
//! The system keychain where Noodle can use one (macOS and Windows), and the
//! preferences file everywhere else, or when the keychain refuses. The page
//! says which, so nobody is told their password is safer than it is. The
//! preferences file is not exported and not saved into projects.

use crate::prefs;

/// Where a secret ended up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Keychain,
    PrefsFile,
}

impl Kept {
    pub fn name(self) -> &'static str {
        match self {
            Kept::Keychain => "the system keychain",
            Kept::PrefsFile => "the preferences file",
        }
    }
}

pub trait Vault: Send {
    /// Keeps `secret` for the source `id`, and says where.
    fn keep(&self, id: &str, secret: &str) -> Kept;
    fn recall(&self, id: &str) -> Option<String>;
    fn forget(&self, id: &str);
    /// Where a secret goes when it is kept, before there is one to keep.
    fn home(&self) -> Kept;
}

/// The keychain if there is one, else the preferences.
pub struct System;

/// The vault a panel uses unless told otherwise: [`System`] in the app, and
/// [`Memory`] under test, so no test reaches the real keychain (on macOS that
/// raises a keychain prompt and leaves items behind).
pub fn standard() -> Box<dyn Vault> {
    #[cfg(not(test))]
    return Box::new(System);
    #[cfg(test)]
    return Box::new(Memory::default());
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod keychain {
    const SERVICE: &str = "Noodle sources";

    fn entry(id: &str) -> Option<keyring::Entry> {
        keyring::Entry::new(SERVICE, id).ok()
    }

    pub fn set(id: &str, secret: &str) -> bool {
        entry(id).is_some_and(|e| e.set_password(secret).is_ok())
    }

    pub fn get(id: &str) -> Option<String> {
        entry(id)?.get_password().ok()
    }

    pub fn delete(id: &str) {
        if let Some(e) = entry(id) {
            let _ = e.delete_credential();
        }
    }

    pub const AVAILABLE: bool = true;
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod keychain {
    pub fn set(_: &str, _: &str) -> bool {
        false
    }

    pub fn get(_: &str) -> Option<String> {
        None
    }

    pub fn delete(_: &str) {}

    pub const AVAILABLE: bool = false;
}

/// Stops a test that reached the real keychain (or the real preferences
/// file's secrets), on every platform: tests use [`Memory`], which
/// [`Sounds`](super::Sounds) is given by default under `cfg(test)`.
fn not_under_test() {
    #[cfg(test)]
    panic!("a test reached the system keychain; give it vault::Memory");
}

impl Vault for System {
    fn keep(&self, id: &str, secret: &str) -> Kept {
        not_under_test();
        if keychain::set(id, secret) {
            prefs::remember_source_secret(id, None);
            Kept::Keychain
        } else {
            prefs::remember_source_secret(id, Some(secret));
            Kept::PrefsFile
        }
    }

    fn recall(&self, id: &str) -> Option<String> {
        not_under_test();
        keychain::get(id).or_else(|| prefs::source_secret(id))
    }

    fn forget(&self, id: &str) {
        not_under_test();
        keychain::delete(id);
        prefs::remember_source_secret(id, None);
    }

    fn home(&self) -> Kept {
        if keychain::AVAILABLE {
            Kept::Keychain
        } else {
            Kept::PrefsFile
        }
    }
}

/// Secrets held in memory, for tests. It says it is the keychain.
#[cfg(test)]
#[derive(Default, Clone)]
pub struct Memory(pub std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>);

#[cfg(test)]
impl Vault for Memory {
    fn keep(&self, id: &str, secret: &str) -> Kept {
        self.0.lock().unwrap().insert(id.into(), secret.into());
        Kept::Keychain
    }

    fn recall(&self, id: &str) -> Option<String> {
        self.0.lock().unwrap().get(id).cloned()
    }

    fn forget(&self, id: &str) {
        self.0.lock().unwrap().remove(id);
    }

    fn home(&self) -> Kept {
        Kept::Keychain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_under_test_keep_secrets_in_memory() {
        let vault = standard();
        assert_eq!(vault.keep("a", "s3cret"), Kept::Keychain);
        assert_eq!(vault.recall("a").as_deref(), Some("s3cret"));
        vault.forget("a");
        assert_eq!(vault.recall("a"), None);
    }

    // The guard stops a test before it reaches the keychain, so this never
    // touches it. Each call is checked on its own.
    #[test]
    #[should_panic(expected = "reached the system keychain")]
    fn a_test_that_reaches_the_keychain_is_stopped_on_keep() {
        System.keep("noodle-test", "nope");
    }

    #[test]
    #[should_panic(expected = "reached the system keychain")]
    fn a_test_that_reaches_the_keychain_is_stopped_on_recall() {
        System.recall("noodle-test");
    }

    #[test]
    #[should_panic(expected = "reached the system keychain")]
    fn a_test_that_reaches_the_keychain_is_stopped_on_forget() {
        System.forget("noodle-test");
    }

    #[test]
    fn the_system_vault_says_where_secrets_go() {
        let expected = if cfg!(any(target_os = "macos", target_os = "windows")) {
            Kept::Keychain
        } else {
            Kept::PrefsFile
        };
        assert_eq!(System.home(), expected);
    }
}
