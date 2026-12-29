//! Operator-only offline backup tooling: `my-cms-api backup decrypt <zip> <out-dir>`.
//!
//! Reads the one key from `CMS_ENCRYPTION_KEY_FILE` and, for packages made before it existed,
//! the transition settings `BACKUP_ENCRYPTION_KEY_ID` and `BACKUP_ENCRYPTION_KEY_FILE`. Either
//! is enough. It never contacts a database or the network and never executes anything found in
//! the package. Failures print only a stable reason code.
use domain_backup::domain::config::LEGACY_KEY_SETTINGS;
use domain_backup::package::{decrypt_to_dir, Limits};
use secret_crypto::settings::load_offline_key_set;
use std::{env, path::Path, process::ExitCode};

const LIMITS: Limits = Limits {
    max_entries: 20_000,
    max_entry_bytes: 256 * 1024 * 1024,
    max_total_bytes: 1024 * 1024 * 1024,
};

const USAGE: &str = "Usage: my-cms-api backup decrypt <zip> <out-dir>\n\
     Reads the key from CMS_ENCRYPTION_KEY_FILE (default /run/secrets/cms_encryption_key).\n\
     For a package made before that key existed, also set BACKUP_ENCRYPTION_KEY_ID and \
     BACKUP_ENCRYPTION_KEY_FILE (default /run/secrets/backup_encryption_key). To read with the \
     old key only, leave CMS_ENCRYPTION_KEY_FILE unset or empty.\n\
     Every key file must have mode 0600 or 0400.\n\
     <out-dir> must not exist; it is created with mode 0700.";

#[derive(Debug, PartialEq, Eq)]
enum CliError {
    Usage,
    /// A stable, secret-free reason code.
    Failed(&'static str),
}

fn run(args: &[String], env: impl Fn(&str) -> Option<String>) -> Result<(), CliError> {
    let [cmd, zip, out] = args else {
        return Err(CliError::Usage);
    };
    if cmd != "decrypt" {
        return Err(CliError::Usage);
    }
    // Every key is checked before anything is written.
    let keys = load_offline_key_set(env, LEGACY_KEY_SETTINGS)
        .map_err(|error| CliError::Failed(error.code))?;
    decrypt_to_dir(Path::new(zip), Path::new(out), &keys, &LIMITS)
        .map_err(|e| CliError::Failed(e.reason_code()))
}

pub async fn handle_args(args: &[String]) -> ExitCode {
    match run(args, |k| env::var(k).ok()) {
        Ok(()) => {
            eprintln!("decrypt ok");
            ExitCode::SUCCESS
        }
        Err(CliError::Usage) => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
        Err(CliError::Failed(code)) => {
            eprintln!("decrypt failed: {code}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_backup::package::{Counts, ManifestMeta, PackageWriter, SourceInfo, Versions};
    use secret_crypto::{KeyRing, MasterKey};
    use std::collections::HashMap;
    use std::io::Cursor;
    use std::path::PathBuf;

    const OLD_KEY: &str = "AwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwM=";
    const NEW_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    fn package(key: MasterKey) -> Vec<u8> {
        let keys = KeyRing::new(key, None).unwrap();
        let mut w =
            PackageWriter::new(Cursor::new(Vec::new()), uuid::Uuid::from_u128(1), &keys).unwrap();
        w.add_component("database", "database.dump.enc", b"dump bytes")
            .unwrap();
        w.add_component("storage_blob", "storage/blobs/0.enc", b"blob")
            .unwrap();
        let meta = ManifestMeta {
            created_at: chrono::Utc::now(),
            source: SourceInfo {
                instance_id: "i".into(),
                label: "l".into(),
                environment: "test".into(),
            },
            versions: Versions {
                pg_major: 17,
                pg_server_version: "17.0".into(),
                app_migrations: Default::default(),
                auth_schema_version: "1".into(),
                storage_migration: 1,
            },
            consistency: "quiesced".into(),
            counts: Counts {
                tables: Default::default(),
                auth_users: 0,
                storage_buckets: 0,
                storage_objects: 0,
            },
            flagged_objects: vec![],
        };
        w.finish(meta).unwrap().into_inner()
    }

    #[test]
    fn wrong_arguments_print_usage() {
        let no_env = |_: &str| None;
        for a in [
            args(&[]),
            args(&["decrypt"]),
            args(&["decrypt", "a"]),
            args(&["decrypt", "a", "b", "c"]),
            args(&["create"]),
            args(&["list"]),
            args(&["restore", "id"]),
            args(&["--help"]),
        ] {
            assert_eq!(run(&a, no_env), Err(CliError::Usage), "{a:?}");
        }
    }

    #[tokio::test]
    async fn usage_exit_code_is_failure() {
        assert_eq!(handle_args(&args(&["nope"])).await, ExitCode::FAILURE);
    }

    /// One run of the command: an old and a new package, and key files in a private folder.
    struct Offline {
        dir: tempfile::TempDir,
        env: HashMap<&'static str, String>,
    }

    impl Offline {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let old = MasterKey::from_base64("k1", OLD_KEY).unwrap();
            let new = MasterKey::from_key_material(NEW_KEY).unwrap();
            std::fs::write(dir.path().join("old.zip"), package(old)).unwrap();
            std::fs::write(dir.path().join("new.zip"), package(new)).unwrap();
            std::fs::write(dir.path().join("junk.zip"), b"junk").unwrap();
            Self {
                dir,
                env: HashMap::new(),
            }
        }

        fn key(mut self, setting: &'static str, content: &str, mode: u32) -> Self {
            let path = self.dir.path().join(setting);
            std::fs::write(&path, content).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            }
            let _ = mode;
            self.env
                .insert(setting, path.to_string_lossy().into_owned());
            self
        }

        fn set(mut self, setting: &'static str, value: &str) -> Self {
            self.env.insert(setting, value.to_owned());
            self
        }

        fn new_key(self) -> Self {
            self.key("CMS_ENCRYPTION_KEY_FILE", NEW_KEY, 0o600)
        }

        fn old_pair(self) -> Self {
            self.set("BACKUP_ENCRYPTION_KEY_ID", "k1").key(
                "BACKUP_ENCRYPTION_KEY_FILE",
                &format!("{OLD_KEY}\n"),
                0o400,
            )
        }

        fn out(&self) -> PathBuf {
            self.dir.path().join("out")
        }

        fn decrypt(&self, zip: &str) -> Result<(), CliError> {
            let zip = self.dir.path().join(zip);
            run(
                &args(&[
                    "decrypt",
                    zip.to_str().unwrap(),
                    self.out().to_str().unwrap(),
                ]),
                |name| self.env.get(name).cloned(),
            )
        }

        fn assert_refused(&self, zip: &str, code: &'static str) {
            assert_eq!(self.decrypt(zip), Err(CliError::Failed(code)));
            assert!(!self.out().exists(), "{code}: no output folder");
        }
    }

    #[test]
    fn old_pair_alone_opens_an_old_package() {
        let offline = Offline::new().old_pair();
        offline.decrypt("old.zip").unwrap();
        let out = offline.out();
        assert_eq!(
            std::fs::read(out.join("database.dump")).unwrap(),
            b"dump bytes"
        );
        assert_eq!(std::fs::read(out.join("storage/blobs/0")).unwrap(), b"blob");
        assert!(out.join("manifest.json").is_file());

        // refuses to write into an existing directory
        assert_eq!(
            offline.decrypt("old.zip"),
            Err(CliError::Failed("IO_ERROR"))
        );
    }

    #[test]
    fn empty_new_key_setting_counts_as_absent() {
        let offline = Offline::new().old_pair().set("CMS_ENCRYPTION_KEY_FILE", "");
        offline.decrypt("old.zip").unwrap();
    }

    #[test]
    fn new_key_alone_opens_a_new_package() {
        Offline::new().new_key().decrypt("new.zip").unwrap();
    }

    #[test]
    fn both_keys_open_both_packages() {
        for zip in ["old.zip", "new.zip"] {
            Offline::new().new_key().old_pair().decrypt(zip).unwrap();
        }
    }

    #[test]
    fn package_of_a_key_that_is_not_loaded_is_unknown() {
        Offline::new()
            .new_key()
            .assert_refused("old.zip", "UNKNOWN_KEY_ID");
        Offline::new()
            .old_pair()
            .assert_refused("new.zip", "UNKNOWN_KEY_ID");
    }

    #[test]
    fn no_key_at_all_is_unreadable() {
        Offline::new().assert_refused("new.zip", "KEY_FILE_UNREADABLE");
    }

    #[test]
    fn bad_new_key_is_an_error_even_with_the_old_pair() {
        Offline::new()
            .old_pair()
            .set("CMS_ENCRYPTION_KEY_FILE", "/no/such/file")
            .assert_refused("old.zip", "KEY_FILE_UNREADABLE");
        Offline::new()
            .old_pair()
            .key("CMS_ENCRYPTION_KEY_FILE", "not a key", 0o600)
            .assert_refused("old.zip", "INVALID_KEY");
    }

    #[test]
    fn bad_previous_key_is_an_error() {
        Offline::new()
            .new_key()
            .set("CMS_PREVIOUS_ENCRYPTION_KEY_FILE", "/no/such/file")
            .assert_refused("new.zip", "KEY_FILE_UNREADABLE");
    }

    #[cfg(unix)]
    #[test]
    fn insecure_key_file_creates_no_output_dir() {
        Offline::new()
            .key("CMS_ENCRYPTION_KEY_FILE", NEW_KEY, 0o644)
            .assert_refused("new.zip", "KEY_FILE_INSECURE_MODE");
        Offline::new()
            .set("BACKUP_ENCRYPTION_KEY_ID", "k1")
            .key("BACKUP_ENCRYPTION_KEY_FILE", OLD_KEY, 0o644)
            .assert_refused("old.zip", "KEY_FILE_INSECURE_MODE");
    }

    #[test]
    fn old_key_problems_have_their_own_codes() {
        Offline::new()
            .key("BACKUP_ENCRYPTION_KEY_FILE", OLD_KEY, 0o600)
            .assert_refused("old.zip", "KEY_ID_MISSING");
        let new_id = MasterKey::from_key_material(NEW_KEY).unwrap();
        Offline::new()
            .new_key()
            .set("BACKUP_ENCRYPTION_KEY_ID", new_id.key_id())
            .key("BACKUP_ENCRYPTION_KEY_FILE", OLD_KEY, 0o600)
            .assert_refused("new.zip", "KEY_ID_CONFLICT");
    }

    #[test]
    fn junk_is_a_corrupt_zip() {
        Offline::new()
            .new_key()
            .assert_refused("junk.zip", "ZIP_CORRUPT");
    }
}
