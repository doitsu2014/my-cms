//! The only reader of the encryption key settings.
//!
//! `CMS_ENCRYPTION_KEY_FILE` names the one key that seals all new data. Every other setting
//! names a key that can only open existing data. Such a key never becomes the active key, so a
//! deployment cannot keep running on the old keys unnoticed.
//!
//! Errors carry the setting name and a fixed code, never the path or the content of a file.

use std::path::Path;

use crate::{load_key_file, load_key_material_file, CryptoError, KeyRing, KeySet, MasterKey};

pub const KEY_FILE_SETTING: &str = "CMS_ENCRYPTION_KEY_FILE";
pub const PREVIOUS_KEY_FILE_SETTING: &str = "CMS_PREVIOUS_ENCRYPTION_KEY_FILE";
const DEFAULT_KEY_FILE: &str = "/run/secrets/cms_encryption_key";
const MAX_LEGACY_KEY_ID_BYTES: usize = 64;

/// The setting names of one transition-only key: its id was chosen by the operator.
#[derive(Debug, Clone, Copy)]
pub struct LegacyKeySettings {
    pub id: &'static str,
    pub file: &'static str,
    /// Used when only the id is set. `None`: both settings are required together.
    pub default_file: Option<&'static str>,
}

/// Why the keys cannot be used. Safe to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{setting}: {code}")]
pub struct KeySettingsError {
    pub setting: &'static str,
    pub code: &'static str,
}

impl KeySettingsError {
    fn new(setting: &'static str, error: &CryptoError) -> Self {
        Self {
            setting,
            code: reason_code(error),
        }
    }
}

fn reason_code(error: &CryptoError) -> &'static str {
    match error {
        CryptoError::KeyFileMissing | CryptoError::KeyFileUnreadable => "KEY_FILE_UNREADABLE",
        CryptoError::KeyFileNotRegular => "KEY_FILE_NOT_REGULAR",
        CryptoError::KeyFileInsecureMode => "KEY_FILE_INSECURE_MODE",
        CryptoError::KeyFileTooLarge => "KEY_FILE_TOO_LARGE",
        CryptoError::KeyIdConflict => "KEY_ID_CONFLICT",
        CryptoError::InvalidKeyFile
        | CryptoError::InvalidKey
        | CryptoError::UnknownKeyId
        | CryptoError::AuthFailed
        | CryptoError::Malformed
        | CryptoError::Random => "INVALID_KEY",
    }
}

/// Loads the active key and every read-only key. All keys must be usable: skipping one would
/// make old data fail later without a cause.
pub fn load_key_ring(
    lookup: impl Fn(&str) -> Option<String>,
    legacy: &[LegacyKeySettings],
) -> Result<KeyRing, KeySettingsError> {
    load_key_ring_with_default(&lookup, legacy, Path::new(DEFAULT_KEY_FILE))
}

fn load_key_ring_with_default(
    lookup: &impl Fn(&str) -> Option<String>,
    legacy: &[LegacyKeySettings],
    default_file: &Path,
) -> Result<KeyRing, KeySettingsError> {
    let active = load_active_key(lookup, default_file)
        .map_err(|e| KeySettingsError::new(KEY_FILE_SETTING, &e))?;
    let opening = load_opening_keys(lookup, legacy, Some(&active))?;
    Ok(KeyRing { active, opening })
}

/// Loads every key for reading old data offline. Only here may the new key be absent: when
/// `CMS_ENCRYPTION_KEY_FILE` is not set, its default file does not exist and a transition key
/// is given. The result cannot encrypt anything.
pub fn load_offline_key_set(
    lookup: impl Fn(&str) -> Option<String>,
    legacy: &[LegacyKeySettings],
) -> Result<KeySet, KeySettingsError> {
    load_offline_key_set_with_default(&lookup, legacy, Path::new(DEFAULT_KEY_FILE))
}

fn load_offline_key_set_with_default(
    lookup: &impl Fn(&str) -> Option<String>,
    legacy: &[LegacyKeySettings],
    default_file: &Path,
) -> Result<KeySet, KeySettingsError> {
    let active = load_active_key(lookup, default_file);
    let may_be_absent = setting(lookup, KEY_FILE_SETTING).is_none()
        && matches!(active, Err(CryptoError::KeyFileMissing));
    match active {
        Err(error) if may_be_absent => {
            let has_legacy_key = legacy.iter().any(|names| {
                setting(lookup, names.id).is_some() || setting(lookup, names.file).is_some()
            });
            if has_legacy_key {
                load_opening_keys(lookup, legacy, None)
            } else {
                Err(KeySettingsError::new(KEY_FILE_SETTING, &error))
            }
        }
        Err(error) => Err(KeySettingsError::new(KEY_FILE_SETTING, &error)),
        Ok(active) => load_opening_keys(lookup, legacy, Some(&active)),
    }
}

fn load_active_key(
    lookup: &impl Fn(&str) -> Option<String>,
    default_file: &Path,
) -> Result<MasterKey, CryptoError> {
    match setting(lookup, KEY_FILE_SETTING) {
        Some(file) => load_key_material_file(Path::new(&file)),
        None => load_key_material_file(default_file),
    }
}

fn load_opening_keys(
    lookup: &impl Fn(&str) -> Option<String>,
    legacy: &[LegacyKeySettings],
    active: Option<&MasterKey>,
) -> Result<KeySet, KeySettingsError> {
    let mut keys = KeySet::default();
    let mut add = |setting, key| {
        keys.insert(key)
            .map_err(|e| KeySettingsError::new(setting, &e))
    };
    if let Some(active) = active {
        add(KEY_FILE_SETTING, active.clone())?;
    }
    if let Some(file) = setting(lookup, PREVIOUS_KEY_FILE_SETTING) {
        let key = load_key_material_file(Path::new(&file))
            .map_err(|e| KeySettingsError::new(PREVIOUS_KEY_FILE_SETTING, &e))?;
        add(PREVIOUS_KEY_FILE_SETTING, key)?;
    }
    for names in legacy {
        if let Some(key) = load_legacy_key(lookup, names)? {
            add(names.id, key)?;
        }
    }
    Ok(keys)
}

fn load_legacy_key(
    lookup: &impl Fn(&str) -> Option<String>,
    names: &LegacyKeySettings,
) -> Result<Option<MasterKey>, KeySettingsError> {
    let failed = |setting, code| Err(KeySettingsError { setting, code });
    let file = setting(lookup, names.file);
    let Some(id) = setting(lookup, names.id) else {
        return match file {
            None => Ok(None),
            Some(_) => failed(names.id, "KEY_ID_MISSING"),
        };
    };
    if !is_valid_legacy_key_id(&id) {
        return failed(names.id, "KEY_ID_INVALID");
    }
    let Some(file) = file.or_else(|| names.default_file.map(str::to_owned)) else {
        return failed(names.file, "KEY_FILE_SETTING_MISSING");
    };
    load_key_file(&id, Path::new(&file))
        .map(Some)
        .map_err(|e| KeySettingsError::new(names.file, &e))
}

/// An empty value counts as absent.
fn setting(lookup: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    lookup(name).filter(|value| !value.is_empty())
}

fn is_valid_legacy_key_id(id: &str) -> bool {
    id.len() <= MAX_LEGACY_KEY_ID_BYTES
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;

    const NEW: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    const OLD: &str = "Hx4dHBsaGRgXFhUUExIREA8ODQwLCgkIBwYFBAMCAQA=";
    const OLDER: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";

    const LEGACY: LegacyKeySettings = LegacyKeySettings {
        id: "OLD_KEY_ID",
        file: "OLD_KEY_FILE",
        default_file: Some("/no/such/default/old_key"),
    };
    const LEGACY_PAIR: LegacyKeySettings = LegacyKeySettings {
        id: "OLDER_KEY_ID",
        file: "OLDER_KEY_FILE",
        default_file: None,
    };

    struct Keys {
        dir: tempfile::TempDir,
        env: HashMap<&'static str, String>,
    }

    impl Keys {
        fn none() -> Self {
            Self {
                dir: tempfile::tempdir().expect("tempdir"),
                env: HashMap::new(),
            }
        }

        fn with_new_key() -> Self {
            let mut keys = Self::none();
            keys.set_file(KEY_FILE_SETTING, NEW, 0o600);
            keys
        }

        fn set(&mut self, name: &'static str, value: impl Into<String>) {
            self.env.insert(name, value.into());
        }

        fn write(&self, name: &str, content: &str, mode: u32) -> PathBuf {
            use std::os::unix::fs::PermissionsExt;
            let path = self.dir.path().join(name);
            std::fs::write(&path, content).expect("write");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("chmod");
            path
        }

        fn set_file(&mut self, name: &'static str, content: &str, mode: u32) {
            let path = self.write(name, content, mode);
            self.set(name, path.to_string_lossy());
        }

        /// The default path of the new key points into the temp dir and does not exist.
        fn load(&self) -> Result<KeyRing, KeySettingsError> {
            load_key_ring_with_default(
                &|name| self.env.get(name).cloned(),
                &[LEGACY, LEGACY_PAIR],
                &self.dir.path().join("default"),
            )
        }

        fn load_offline(&self) -> Result<KeySet, (&'static str, &'static str)> {
            load_offline_key_set_with_default(
                &|name| self.env.get(name).cloned(),
                &[LEGACY, LEGACY_PAIR],
                &self.dir.path().join("default"),
            )
            .map_err(|error| (error.setting, error.code))
        }

        fn set_old_key(&mut self) {
            self.set(LEGACY.id, "old-1");
            self.set_file(LEGACY.file, OLD, 0o600);
        }

        fn error(&self) -> (&'static str, &'static str) {
            let error = self.load().expect_err("must be refused");
            (error.setting, error.code)
        }
    }

    #[test]
    fn one_key_file_is_enough() {
        let ring = Keys::with_new_key().load().expect("ring");
        assert_eq!(ring.active_key_id(), "cms-5403074f696d681c");
    }

    #[test]
    fn default_path_is_used_when_the_setting_is_absent_or_empty() {
        let mut keys = Keys::none();
        keys.write("default", NEW, 0o400);
        assert!(keys.load().is_ok());
        keys.set(KEY_FILE_SETTING, "");
        assert!(keys.load().is_ok());
    }

    #[test]
    fn missing_key_file_is_unreadable() {
        let mut keys = Keys::none();
        assert_eq!(keys.error(), (KEY_FILE_SETTING, "KEY_FILE_UNREADABLE"));
        keys.set(KEY_FILE_SETTING, "/no/such/file");
        assert_eq!(keys.error(), (KEY_FILE_SETTING, "KEY_FILE_UNREADABLE"));
    }

    #[test]
    fn symlink_and_directory_are_not_regular() {
        let mut keys = Keys::none();
        let target = keys.write("target", NEW, 0o600);
        let link = keys.dir.path().join("link");
        std::os::unix::fs::symlink(target, &link).expect("symlink");
        keys.set(KEY_FILE_SETTING, link.to_string_lossy());
        assert_eq!(keys.error(), (KEY_FILE_SETTING, "KEY_FILE_NOT_REGULAR"));
        let dir = keys.dir.path().to_string_lossy().into_owned();
        keys.set(KEY_FILE_SETTING, dir);
        assert_eq!(keys.error(), (KEY_FILE_SETTING, "KEY_FILE_NOT_REGULAR"));
    }

    #[test]
    fn loose_mode_is_insecure() {
        for mode in [0o644, 0o640, 0o700] {
            let mut keys = Keys::none();
            keys.set_file(KEY_FILE_SETTING, NEW, mode);
            assert_eq!(keys.error(), (KEY_FILE_SETTING, "KEY_FILE_INSECURE_MODE"));
        }
    }

    #[test]
    fn oversized_file_is_too_large() {
        let mut keys = Keys::none();
        keys.set_file(KEY_FILE_SETTING, &"A".repeat(4097), 0o600);
        assert_eq!(keys.error(), (KEY_FILE_SETTING, "KEY_FILE_TOO_LARGE"));
    }

    #[test]
    fn empty_malformed_and_short_content_is_an_invalid_key() {
        let thirty_one_bytes = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHg==";
        for content in ["", "not base64!", thirty_one_bytes] {
            let mut keys = Keys::none();
            keys.set_file(KEY_FILE_SETTING, content, 0o600);
            assert_eq!(keys.error(), (KEY_FILE_SETTING, "INVALID_KEY"));
        }
    }

    #[test]
    fn old_file_without_its_id_is_an_error() {
        let mut keys = Keys::with_new_key();
        keys.set_file(LEGACY.file, OLD, 0o600);
        assert_eq!(keys.error(), (LEGACY.id, "KEY_ID_MISSING"));
        keys.set(LEGACY.id, "");
        assert_eq!(keys.error(), (LEGACY.id, "KEY_ID_MISSING"));
    }

    #[test]
    fn unsafe_old_id_is_an_error() {
        let too_long = "a".repeat(65);
        for id in ["bad|id", " padded", "a/b", too_long.as_str()] {
            let mut keys = Keys::with_new_key();
            keys.set_file(LEGACY.file, OLD, 0o600);
            keys.set(LEGACY.id, id);
            assert_eq!(keys.error(), (LEGACY.id, "KEY_ID_INVALID"), "{id}");
        }
    }

    #[test]
    fn old_id_alone_uses_the_old_default_path() {
        let mut keys = Keys::with_new_key();
        keys.set(LEGACY.id, "old-1");
        assert_eq!(keys.error(), (LEGACY.file, "KEY_FILE_UNREADABLE"));

        let path = keys.write("old-default", OLD, 0o600);
        let default_file: &'static str = path.to_string_lossy().into_owned().leak();
        let legacy = LegacyKeySettings {
            default_file: Some(default_file),
            ..LEGACY
        };
        let ring = load_key_ring(|name| keys.env.get(name).cloned(), &[legacy]).expect("ring");
        assert!(ring.contains_key_id("old-1"));
    }

    #[test]
    fn old_pair_without_a_default_needs_both_settings() {
        let mut keys = Keys::with_new_key();
        keys.set(LEGACY_PAIR.id, "older-1");
        assert_eq!(keys.error(), (LEGACY_PAIR.file, "KEY_FILE_SETTING_MISSING"));
    }

    #[test]
    fn unusable_old_key_refuses_the_ring() {
        let mut keys = Keys::with_new_key();
        keys.set(LEGACY.id, "old-1");
        keys.set_file(LEGACY.file, OLD, 0o644);
        assert_eq!(keys.error(), (LEGACY.file, "KEY_FILE_INSECURE_MODE"));
    }

    #[test]
    fn same_id_with_other_bytes_is_a_conflict() {
        let mut keys = Keys::with_new_key();
        keys.set(LEGACY.id, "old-1");
        keys.set_file(LEGACY.file, OLD, 0o600);
        keys.set(LEGACY_PAIR.id, "old-1");
        keys.set_file(LEGACY_PAIR.file, OLDER, 0o600);
        assert_eq!(keys.error(), (LEGACY_PAIR.id, "KEY_ID_CONFLICT"));
    }

    #[test]
    fn old_id_that_copies_the_active_id_with_other_bytes_is_a_conflict() {
        let mut keys = Keys::with_new_key();
        keys.set(LEGACY.id, "cms-5403074f696d681c");
        keys.set_file(LEGACY.file, OLD, 0o600);
        assert_eq!(keys.error(), (LEGACY.id, "KEY_ID_CONFLICT"));
    }

    #[test]
    fn unusable_previous_key_refuses_the_ring() {
        let mut keys = Keys::with_new_key();
        keys.set(PREVIOUS_KEY_FILE_SETTING, "/no/such/file");
        assert_eq!(
            keys.error(),
            (PREVIOUS_KEY_FILE_SETTING, "KEY_FILE_UNREADABLE")
        );
        keys.set(PREVIOUS_KEY_FILE_SETTING, "");
        assert!(keys.load().is_ok(), "empty counts as absent");
    }

    #[test]
    fn previous_key_equal_to_the_active_key_is_accepted_once() {
        let mut keys = Keys::with_new_key();
        keys.set_file(PREVIOUS_KEY_FILE_SETTING, NEW, 0o600);
        let ring = keys.load().expect("ring");
        assert_eq!(ring.opening_keys().keys.len(), 1);
    }

    #[test]
    fn read_only_keys_are_loaded_beside_the_active_key() {
        let mut keys = Keys::with_new_key();
        keys.set_file(PREVIOUS_KEY_FILE_SETTING, OLDER, 0o600);
        keys.set(LEGACY.id, "old-1");
        keys.set_file(LEGACY.file, OLD, 0o600);
        let ring = keys.load().expect("ring");
        assert_eq!(ring.active_key_id(), "cms-5403074f696d681c");
        assert!(ring.contains_key_id("old-1"));
        assert_eq!(ring.opening_keys().keys.len(), 3);
    }

    #[test]
    fn old_keys_alone_never_become_active() {
        let mut keys = Keys::none();
        keys.set(LEGACY.id, "old-1");
        keys.set_file(LEGACY.file, OLD, 0o600);
        keys.set_file(PREVIOUS_KEY_FILE_SETTING, OLDER, 0o600);
        assert_eq!(keys.error(), (KEY_FILE_SETTING, "KEY_FILE_UNREADABLE"));
    }

    #[test]
    fn offline_old_key_alone_is_enough_when_no_new_key_exists() {
        let mut keys = Keys::none();
        keys.set_old_key();
        for new_key_setting in [None, Some("")] {
            if let Some(value) = new_key_setting {
                keys.set(KEY_FILE_SETTING, value);
            }
            let set = keys.load_offline().expect("old key only");
            assert!(set.get("old-1").is_some());
            assert_eq!(set.keys.len(), 1);
        }
    }

    #[test]
    fn offline_without_any_key_is_unreadable() {
        assert_eq!(
            Keys::none().load_offline().expect_err("no key"),
            (KEY_FILE_SETTING, "KEY_FILE_UNREADABLE")
        );
    }

    #[test]
    fn offline_bad_default_file_is_an_error_even_with_the_old_key() {
        let mut keys = Keys::none();
        keys.set_old_key();
        keys.write("default", NEW, 0o644);
        assert_eq!(
            keys.load_offline().expect_err("loose default"),
            (KEY_FILE_SETTING, "KEY_FILE_INSECURE_MODE")
        );
    }

    #[test]
    fn offline_new_key_setting_must_be_usable_when_set() {
        let mut keys = Keys::none();
        keys.set_old_key();
        keys.set(KEY_FILE_SETTING, "/no/such/file");
        assert_eq!(
            keys.load_offline().expect_err("missing file"),
            (KEY_FILE_SETTING, "KEY_FILE_UNREADABLE")
        );
    }

    #[test]
    fn offline_previous_key_must_be_usable_when_set() {
        let mut keys = Keys::none();
        keys.set_old_key();
        keys.set(PREVIOUS_KEY_FILE_SETTING, "/no/such/file");
        assert_eq!(
            keys.load_offline().expect_err("missing file"),
            (PREVIOUS_KEY_FILE_SETTING, "KEY_FILE_UNREADABLE")
        );
    }

    #[test]
    fn offline_loads_new_and_old_keys_together() {
        let mut keys = Keys::with_new_key();
        keys.set_old_key();
        assert_eq!(keys.load_offline().expect("both").keys.len(), 2);
    }

    #[test]
    fn errors_hold_no_path_or_content() {
        let mut keys = Keys::none();
        keys.set_file(KEY_FILE_SETTING, "secret-looking-content", 0o600);
        let error = keys.load().expect_err("invalid");
        assert_eq!(error.to_string(), "CMS_ENCRYPTION_KEY_FILE: INVALID_KEY");
    }
}
