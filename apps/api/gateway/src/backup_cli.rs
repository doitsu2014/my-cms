//! Operator-only offline backup tooling: `my-cms-api backup decrypt <zip> <out-dir>`.
//!
//! Decrypts a backup package with the master key from `BACKUP_ENCRYPTION_KEY_FILE` (default
//! `/run/secrets/backup_encryption_key`, base64 of 32 bytes) and the key id from
//! `BACKUP_ENCRYPTION_KEY_ID`. It never contacts a database or the network and never executes
//! anything found in the package. Failures print only a stable reason code.
use domain_backup::package::{decrypt_to_dir, Limits};
use secret_crypto::{KeySet, MasterKey};
use std::{env, fs, path::Path, process::ExitCode};

const DEFAULT_KEY_FILE: &str = "/run/secrets/backup_encryption_key";
const LIMITS: Limits = Limits {
    max_entries: 20_000,
    max_entry_bytes: 256 * 1024 * 1024,
    max_total_bytes: 1024 * 1024 * 1024,
};

const USAGE: &str = "Usage: my-cms-api backup decrypt <zip> <out-dir>\n\
     Reads the master key from BACKUP_ENCRYPTION_KEY_FILE (default \
     /run/secrets/backup_encryption_key) and its id from BACKUP_ENCRYPTION_KEY_ID.\n\
     <out-dir> must not exist; it is created with mode 0700.";

#[derive(Debug, PartialEq, Eq)]
enum CliError {
    Usage,
    /// A stable, secret-free reason code.
    Failed(&'static str),
}

fn master_key(env: &impl Fn(&str) -> Option<String>) -> Result<KeySet, CliError> {
    let key_id = env("BACKUP_ENCRYPTION_KEY_ID")
        .filter(|v| !v.is_empty())
        .ok_or(CliError::Failed("KEY_ID_MISSING"))?;
    let key_file = env("BACKUP_ENCRYPTION_KEY_FILE").unwrap_or_else(|| DEFAULT_KEY_FILE.to_owned());
    let b64 = fs::read_to_string(key_file).map_err(|_| CliError::Failed("KEY_FILE_UNREADABLE"))?;
    MasterKey::from_base64(&key_id, b64.trim_end())
        .and_then(|key| KeySet::new([key]))
        .map_err(|_| CliError::Failed("INVALID_KEY"))
}

fn run(args: &[String], env: impl Fn(&str) -> Option<String>) -> Result<(), CliError> {
    let [cmd, zip, out] = args else {
        return Err(CliError::Usage);
    };
    if cmd != "decrypt" {
        return Err(CliError::Usage);
    }
    let keys = master_key(&env)?;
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
    use std::io::Cursor;

    const KEY_B64: &str = "AwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwM=";

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    fn env_with<'a>(
        key_file: &'a Path,
        key_id: Option<&'a str>,
    ) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| match k {
            "BACKUP_ENCRYPTION_KEY_FILE" => Some(key_file.to_string_lossy().into_owned()),
            "BACKUP_ENCRYPTION_KEY_ID" => key_id.map(str::to_owned),
            _ => None,
        }
    }

    fn package() -> Vec<u8> {
        let keys =
            secret_crypto::KeyRing::new(MasterKey::from_base64("k1", KEY_B64).unwrap(), None)
                .unwrap();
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

    #[test]
    fn decrypt_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("b.zip");
        std::fs::write(&zip, package()).unwrap();
        let key_file = tmp.path().join("key");
        std::fs::write(&key_file, format!("{KEY_B64}\n")).unwrap();
        let out = tmp.path().join("out");
        let a = args(&["decrypt", zip.to_str().unwrap(), out.to_str().unwrap()]);

        run(&a, env_with(&key_file, Some("k1"))).unwrap();
        assert_eq!(
            std::fs::read(out.join("database.dump")).unwrap(),
            b"dump bytes"
        );
        assert_eq!(std::fs::read(out.join("storage/blobs/0")).unwrap(), b"blob");
        assert!(out.join("manifest.json").is_file());

        // refuses to write into an existing directory
        assert_eq!(
            run(&a, env_with(&key_file, Some("k1"))),
            Err(CliError::Failed("IO_ERROR"))
        );
    }

    #[test]
    fn decrypt_failures_report_only_reason_codes() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("b.zip");
        std::fs::write(&zip, package()).unwrap();
        let key_file = tmp.path().join("key");
        std::fs::write(&key_file, KEY_B64).unwrap();
        let bad_key = tmp.path().join("bad");
        std::fs::write(&bad_key, "not a key").unwrap();
        let junk = tmp.path().join("junk.zip");
        std::fs::write(&junk, b"junk").unwrap();
        let go = |zip: &Path, env: &dyn Fn(&str) -> Option<String>| {
            // every case fails before the output directory would be created
            let out = tmp.path().join("out");
            run(
                &args(&["decrypt", zip.to_str().unwrap(), out.to_str().unwrap()]),
                env,
            )
        };

        assert_eq!(
            go(&zip, &env_with(&key_file, None)),
            Err(CliError::Failed("KEY_ID_MISSING"))
        );
        assert_eq!(
            go(&zip, &env_with(&key_file, Some("other"))),
            Err(CliError::Failed("UNKNOWN_KEY_ID"))
        );
        assert_eq!(
            go(&zip, &env_with(&bad_key, Some("k1"))),
            Err(CliError::Failed("INVALID_KEY"))
        );
        assert_eq!(
            go(&zip, &env_with(&tmp.path().join("missing"), Some("k1"))),
            Err(CliError::Failed("KEY_FILE_UNREADABLE"))
        );
        assert_eq!(
            go(&junk, &env_with(&key_file, Some("k1"))),
            Err(CliError::Failed("ZIP_CORRUPT"))
        );
    }
}
