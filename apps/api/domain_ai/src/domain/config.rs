//! AI configuration: transport policy and fail-closed key-ring loading.

use secret_crypto::settings::{load_key_ring, KeySettingsError, LegacyKeySettings};
use secret_crypto::KeyRing;

use crate::domain::provider::{transport_from_bind_host, Transport};

/// Transition only: the AI keys from before `CMS_ENCRYPTION_KEY_FILE`. They open the stored
/// provider key until `ai rotate-credentials` has moved it to the one key.
pub const LEGACY_KEY_SETTINGS: &[LegacyKeySettings] = &[
    LegacyKeySettings {
        id: "AI_ENCRYPTION_KEY_ID",
        file: "AI_ENCRYPTION_KEY_FILE",
        default_file: Some("/run/secrets/ai_encryption_key"),
    },
    LegacyKeySettings {
        id: "AI_PREVIOUS_ENCRYPTION_KEY_ID",
        file: "AI_PREVIOUS_ENCRYPTION_KEY_FILE",
        default_file: None,
    },
];

#[derive(Clone)]
pub enum KeyStorageState {
    Available(KeyRing),
    Unavailable(KeySettingsError),
}

impl std::fmt::Debug for KeyStorageState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Available(_) => f.write_str("Available(<redacted>)"),
            Self::Unavailable(error) => write!(f, "Unavailable({error})"),
        }
    }
}

/// Loaded AI configuration. A missing or invalid key never prevents the CMS from starting; it
/// leaves key storage unavailable and makes credential operations fail closed.
#[derive(Clone)]
pub struct AiConfig {
    transport: Transport,
    key_storage: KeyStorageState,
}

impl std::fmt::Debug for AiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiConfig")
            .field("transport", &self.transport)
            .field("key_storage", &self.key_storage)
            .finish()
    }
}

/// Alias used by the service and handlers for the loaded configuration state.
pub type AiConfigState = AiConfig;

impl AiConfig {
    /// Loads from the process environment, deriving transport from `HOST` (default loopback).
    pub fn from_env() -> Self {
        let lookup = |key: &str| std::env::var(key).ok();
        let bind_host = lookup("HOST").unwrap_or_else(|| "127.0.0.1".to_owned());
        Self::load(lookup, &bind_host)
    }

    /// Loads from an injected lookup and the effective bind host (no process-env mutation).
    pub fn load<F>(lookup: F, bind_host: &str) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let transport = transport_from_bind_host(bind_host);
        let key_storage = load_key_storage(&lookup);
        Self {
            transport,
            key_storage,
        }
    }

    pub fn transport(&self) -> Transport {
        self.transport
    }

    pub fn key_storage_available(&self) -> bool {
        matches!(self.key_storage, KeyStorageState::Available(_))
    }

    pub fn key_ring(&self) -> Option<&KeyRing> {
        match &self.key_storage {
            KeyStorageState::Available(ring) => Some(ring),
            KeyStorageState::Unavailable(_) => None,
        }
    }

    /// Why no key can be used, for the start log. Holds a setting name and a fixed code only.
    pub fn key_error(&self) -> Option<KeySettingsError> {
        match &self.key_storage {
            KeyStorageState::Available(_) => None,
            KeyStorageState::Unavailable(error) => Some(*error),
        }
    }
}

fn load_key_storage<F>(lookup: &F) -> KeyStorageState
where
    F: Fn(&str) -> Option<String>,
{
    match load_key_ring(lookup, LEGACY_KEY_SETTINGS) {
        Ok(ring) => KeyStorageState::Available(ring),
        Err(error) => KeyStorageState::Unavailable(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const KEY_A: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    const KEY_B: &str = "Hx4dHBsaGRgXFhUUExIREA8ODQwLCgkIBwYFBAMCAQA=";
    const KEY_C: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";

    fn write_key(dir: &std::path::Path, name: &str, content: &str, mode: u32) -> String {
        let path = dir.join(name);
        std::fs::write(&path, content).expect("write key");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        }
        #[cfg(not(unix))]
        let _ = mode;
        path.to_string_lossy().into_owned()
    }

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn load(pairs: &[(&str, &str)], host: &str) -> AiConfig {
        let map = env(pairs);
        AiConfig::load(|k| map.get(k).cloned(), host)
    }

    #[test]
    fn one_key_setting_makes_storage_available() {
        let dir = tempfile::tempdir().expect("tempdir");
        let key = write_key(dir.path(), "key", KEY_A, 0o600);
        let config = load(&[("CMS_ENCRYPTION_KEY_FILE", &key)], "127.0.0.1");
        assert!(config.key_storage_available());
        assert_eq!(config.key_error(), None);
        assert_eq!(
            config.key_ring().expect("ring").active_key_id(),
            "cms-5403074f696d681c"
        );
    }

    #[test]
    fn missing_key_is_unavailable_and_names_the_setting() {
        let config = load(&[("CMS_ENCRYPTION_KEY_FILE", "/no/such/file")], "127.0.0.1");
        assert!(!config.key_storage_available());
        assert!(config.key_ring().is_none());
        let error = config.key_error().expect("error");
        assert_eq!(
            (error.setting, error.code),
            ("CMS_ENCRYPTION_KEY_FILE", "KEY_FILE_UNREADABLE")
        );
    }

    #[test]
    fn old_ai_keys_are_read_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let new = write_key(dir.path(), "new", KEY_A, 0o600);
        let old = write_key(dir.path(), "old", KEY_B, 0o600);
        let older = write_key(dir.path(), "older", KEY_C, 0o600);
        let config = load(
            &[
                ("CMS_ENCRYPTION_KEY_FILE", &new),
                ("AI_ENCRYPTION_KEY_ID", "ai-key-2"),
                ("AI_ENCRYPTION_KEY_FILE", &old),
                ("AI_PREVIOUS_ENCRYPTION_KEY_ID", "ai-key-1"),
                ("AI_PREVIOUS_ENCRYPTION_KEY_FILE", &older),
            ],
            "127.0.0.1",
        );
        let ring = config.key_ring().expect("ring");
        assert!(ring.contains_key_id("ai-key-1") && ring.contains_key_id("ai-key-2"));
        assert_eq!(ring.active_key_id(), "cms-5403074f696d681c");
    }

    #[test]
    fn incomplete_previous_pair_fails_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let new = write_key(dir.path(), "new", KEY_A, 0o600);
        for (setting, value, expected) in [
            (
                "AI_PREVIOUS_ENCRYPTION_KEY_ID",
                "ai-key-1",
                (
                    "AI_PREVIOUS_ENCRYPTION_KEY_FILE",
                    "KEY_FILE_SETTING_MISSING",
                ),
            ),
            (
                "AI_PREVIOUS_ENCRYPTION_KEY_FILE",
                new.as_str(),
                ("AI_PREVIOUS_ENCRYPTION_KEY_ID", "KEY_ID_MISSING"),
            ),
        ] {
            let config = load(
                &[("CMS_ENCRYPTION_KEY_FILE", new.as_str()), (setting, value)],
                "127.0.0.1",
            );
            let error = config.key_error().expect("unavailable");
            assert_eq!((error.setting, error.code), expected);
        }
    }

    #[test]
    fn broken_old_backup_key_does_not_affect_ai() {
        let dir = tempfile::tempdir().expect("tempdir");
        let new = write_key(dir.path(), "new", KEY_A, 0o600);
        let config = load(
            &[
                ("CMS_ENCRYPTION_KEY_FILE", &new),
                ("BACKUP_ENCRYPTION_KEY_ID", "backup-key-1"),
                ("BACKUP_ENCRYPTION_KEY_FILE", "/no/such/file"),
            ],
            "127.0.0.1",
        );
        assert!(config.key_storage_available());
    }

    #[test]
    fn transport_follows_host_and_debug_redacts_keys() {
        let dir = tempfile::tempdir().expect("tempdir");
        let key_file = write_key(dir.path(), "a", KEY_A, 0o600);
        let pairs = [("CMS_ENCRYPTION_KEY_FILE", key_file.as_str())];
        assert_eq!(load(&pairs, "127.0.0.1").transport(), Transport::Loopback);
        assert_eq!(load(&pairs, "::1").transport(), Transport::Loopback);
        assert_eq!(load(&pairs, "0.0.0.0").transport(), Transport::Proxied);

        let debug = format!("{:?}", load(&pairs, "0.0.0.0"));
        assert!(
            debug.contains("<redacted>") || debug.contains("Available"),
            "{debug}"
        );
        assert!(!debug.contains(KEY_A), "{debug}");
    }
}
