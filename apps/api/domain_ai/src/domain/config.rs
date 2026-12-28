//! AI configuration: transport policy and fail-closed key-ring loading.

use std::path::Path;

use secret_crypto::{load_key_file, KeyRing};

use crate::domain::provider::{transport_from_bind_host, Transport};

pub const DEFAULT_KEY_FILE: &str = "/run/secrets/ai_encryption_key";

#[derive(Clone)]
pub enum KeyStorageState {
    Available(KeyRing),
    Unavailable,
}

impl std::fmt::Debug for KeyStorageState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Available(_) => f.write_str("Available(<redacted>)"),
            Self::Unavailable => f.write_str("Unavailable"),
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

fn is_safe_key_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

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
            KeyStorageState::Unavailable => None,
        }
    }
}

fn load_key_storage<F>(lookup: &F) -> KeyStorageState
where
    F: Fn(&str) -> Option<String>,
{
    let Some(active_id) = lookup("AI_ENCRYPTION_KEY_ID").filter(|id| is_safe_key_id(id)) else {
        return KeyStorageState::Unavailable;
    };
    let active_file =
        lookup("AI_ENCRYPTION_KEY_FILE").unwrap_or_else(|| DEFAULT_KEY_FILE.to_owned());
    let Ok(active) = load_key_file(&active_id, Path::new(&active_file)) else {
        return KeyStorageState::Unavailable;
    };

    let previous_id = lookup("AI_PREVIOUS_ENCRYPTION_KEY_ID");
    let previous_file = lookup("AI_PREVIOUS_ENCRYPTION_KEY_FILE");
    let previous = match (previous_id, previous_file) {
        (None, None) => None,
        (Some(id), Some(file)) => {
            if !is_safe_key_id(&id) || id == active_id || file.is_empty() {
                return KeyStorageState::Unavailable;
            }
            let Ok(key) = load_key_file(&id, Path::new(&file)) else {
                return KeyStorageState::Unavailable;
            };
            Some(key)
        }
        _ => return KeyStorageState::Unavailable,
    };

    match KeyRing::new(active, previous) {
        Ok(ring) => KeyStorageState::Available(ring),
        Err(_) => KeyStorageState::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const KEY_A: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    const KEY_B: &str = "Hx4dHBsaGRgXFhUUExIREA8ODQwLCgkIBwYFBAMCAQA=";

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
    fn missing_or_invalid_key_config_yields_unavailable_without_panicking() {
        let dir = tempfile::tempdir().expect("tempdir");
        let key_file = write_key(dir.path(), "key", KEY_A, 0o600);

        let missing_id = load(&[("AI_ENCRYPTION_KEY_FILE", &key_file)], "127.0.0.1");
        assert!(!missing_id.key_storage_available());
        assert!(missing_id.key_ring().is_none());

        let missing_file = load(
            &[
                ("AI_ENCRYPTION_KEY_ID", "ai-key-1"),
                ("AI_ENCRYPTION_KEY_FILE", "/no/such/file"),
            ],
            "127.0.0.1",
        );
        assert!(!missing_file.key_storage_available());

        let invalid_file = write_key(dir.path(), "bad", "not-a-key", 0o600);
        let bad = load(
            &[
                ("AI_ENCRYPTION_KEY_ID", "ai-key-1"),
                ("AI_ENCRYPTION_KEY_FILE", &invalid_file),
            ],
            "127.0.0.1",
        );
        assert!(!bad.key_storage_available());

        let bad_id = load(
            &[
                ("AI_ENCRYPTION_KEY_ID", "bad|id"),
                ("AI_ENCRYPTION_KEY_FILE", &key_file),
            ],
            "127.0.0.1",
        );
        assert!(!bad_id.key_storage_available());

        let default_missing = load(&[("AI_ENCRYPTION_KEY_ID", "ai-key-1")], "127.0.0.1");
        assert!(!default_missing.key_storage_available());
    }

    #[cfg(unix)]
    #[test]
    fn wrong_permissions_make_key_storage_unavailable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let key_file = write_key(dir.path(), "loose", KEY_A, 0o644);
        let config = load(
            &[
                ("AI_ENCRYPTION_KEY_ID", "ai-key-1"),
                ("AI_ENCRYPTION_KEY_FILE", &key_file),
            ],
            "127.0.0.1",
        );
        assert!(!config.key_storage_available());
    }

    #[test]
    fn valid_active_key_builds_ring_and_previous_key_pair_is_required() {
        let dir = tempfile::tempdir().expect("tempdir");
        let key_a = write_key(dir.path(), "a", KEY_A, 0o600);
        let key_b = write_key(dir.path(), "b", KEY_B, 0o600);
        let config = load(
            &[
                ("AI_ENCRYPTION_KEY_ID", "ai-key-1"),
                ("AI_ENCRYPTION_KEY_FILE", &key_a),
            ],
            "127.0.0.1",
        );
        assert!(config.key_storage_available());
        assert_eq!(config.key_ring().expect("ring").active_key_id(), "ai-key-1");

        for pairs in [
            vec![
                ("AI_ENCRYPTION_KEY_ID", "ai-key-2"),
                ("AI_ENCRYPTION_KEY_FILE", key_a.as_str()),
                ("AI_PREVIOUS_ENCRYPTION_KEY_ID", "ai-key-1"),
            ],
            vec![
                ("AI_ENCRYPTION_KEY_ID", "ai-key-2"),
                ("AI_ENCRYPTION_KEY_FILE", key_a.as_str()),
                ("AI_PREVIOUS_ENCRYPTION_KEY_FILE", key_b.as_str()),
            ],
            vec![
                ("AI_ENCRYPTION_KEY_ID", "ai-key-2"),
                ("AI_ENCRYPTION_KEY_FILE", key_a.as_str()),
                ("AI_PREVIOUS_ENCRYPTION_KEY_ID", "ai-key-2"),
                ("AI_PREVIOUS_ENCRYPTION_KEY_FILE", key_b.as_str()),
            ],
        ] {
            let partial = load(&pairs, "127.0.0.1");
            assert!(
                !partial.key_storage_available(),
                "partial or duplicate previous-key config must fail closed"
            );
        }

        let rotated = load(
            &[
                ("AI_ENCRYPTION_KEY_ID", "ai-key-2"),
                ("AI_ENCRYPTION_KEY_FILE", &key_b),
                ("AI_PREVIOUS_ENCRYPTION_KEY_ID", "ai-key-1"),
                ("AI_PREVIOUS_ENCRYPTION_KEY_FILE", &key_a),
            ],
            "127.0.0.1",
        );
        assert!(rotated.key_storage_available());
        let ring = rotated.key_ring().expect("ring");
        assert_eq!(ring.active_key_id(), "ai-key-2");
        assert!(ring.contains_key_id("ai-key-1"));
    }

    #[test]
    fn transport_follows_host_and_debug_redacts_keys() {
        let dir = tempfile::tempdir().expect("tempdir");
        let key_file = write_key(dir.path(), "a", KEY_A, 0o600);
        let pairs = [
            ("AI_ENCRYPTION_KEY_ID", "ai-key-1"),
            ("AI_ENCRYPTION_KEY_FILE", key_file.as_str()),
        ];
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
