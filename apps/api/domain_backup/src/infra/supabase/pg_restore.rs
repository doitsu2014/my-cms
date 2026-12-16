//! `SupabaseRestoreAdapter` (R8, R9, R10): everything that touches a restore target.
//!
//! Safety rules: a package is only read as data. The archive is verified (hash, structure, tag,
//! every checksum) before anything is decrypted; the decrypted dumps are listed with
//! `pg_restore --list` and only plain table-data and sequence entries for expected tables are
//! accepted, so no SQL object, function or extension from a package ever reaches the target. The
//! database part runs in one `psql --single-transaction`; Storage is reconciled through its API.
//! Decrypted files live in a private work directory outside the allocation namespace.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use reqwest::Method;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::catalog::{self, Stage};
use super::{
    parse_jsonl, pg_env, run_tool, storage_url, StoredObject, AUTH_TABLES, BACKUP_OWN_TABLES,
    OBJECTS_ENTRY,
};
use crate::domain::instance::{InstanceRegistry, InstanceSecrets};
use crate::package::crypto::MasterKey;
use crate::package::manifest::Manifest;
use crate::package::{create_dir_private, decrypt_opened, open_package, Limits};
use crate::ports::fixture_storage::{FixtureStorage, StorageKey};
use crate::ports::restore::{
    PreflightOutcome, RestoreAdapter, RestoreError, RestoreWork, StorageApplied,
};

const DATABASE_DUMP: &str = "database.dump";
const AUTH_DUMP: &str = "auth.dump";
const BUCKETS_JSON: &str = "storage/buckets.json";
/// Cap on `pg_restore --list` output and on the SQL text of one dump.
const TOC_MAX: u64 = 8 * 1024 * 1024;
// ponytail: the SQL of a dump is held in memory (alloc max 256 MiB packed); stream to psql's stdin when packages outgrow this.
const SQL_MAX: u64 = 1024 * 1024 * 1024;

/// R8: run inside the restore transaction after the data load. Every OAuth authorization
/// code is marked used and every OAuth access / refresh token revoked, so a token revoked
/// after the backup point cannot come back and MCP clients must re-authorize. Each
/// statement is guarded by `to_regclass`, so it is a no-op when the OAuth tables do not
/// exist (they live in `public`, where the `domain_auth` migrations create them, and are
/// captured only when `app_schemas` includes it). Registered clients are kept. Legacy
/// `mcp_` credentials are deliberately not touched (decision D2).
pub(crate) const RESTORE_CREDENTIAL_INVALIDATION: &str = r#"
DO $$ BEGIN
  IF to_regclass('public.oauth_authorization_codes') IS NOT NULL THEN
    UPDATE public.oauth_authorization_codes SET used_at = NOW() WHERE used_at IS NULL;
  END IF;
END $$;
DO $$ BEGIN
  IF to_regclass('public.oauth_access_tokens') IS NOT NULL THEN
    UPDATE public.oauth_access_tokens SET revoked_at = NOW() WHERE revoked_at IS NULL;
  END IF;
END $$;
DO $$ BEGIN
  IF to_regclass('public.oauth_refresh_tokens') IS NOT NULL THEN
    UPDATE public.oauth_refresh_tokens SET revoked_at = NOW() WHERE revoked_at IS NULL;
  END IF;
END $$;
"#;

/// The single-transaction restore script: truncate, load every dump, then invalidate
/// OAuth credentials (R8).
fn restore_script(tables: &[String], dumps: Vec<Vec<u8>>) -> Vec<u8> {
    let mut script = format!(
        "SET LOCAL session_replication_role = replica;\nTRUNCATE {};\n",
        tables.join(", ")
    )
    .into_bytes();
    for sql in dumps {
        script.extend(sql);
    }
    script.extend_from_slice(RESTORE_CREDENTIAL_INVALIDATION.as_bytes());
    script
}

pub struct SupabaseRestoreAdapter {
    registry: InstanceRegistry,
    master: MasterKey,
    storage: Arc<dyn FixtureStorage>,
    http: reqwest::Client,
    work_root: PathBuf,
    limits: Limits,
}

impl std::fmt::Debug for SupabaseRestoreAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SupabaseRestoreAdapter")
            .finish_non_exhaustive()
    }
}

/// `"schema"."name"` for names made of word characters only; anything else is refused.
fn quoted(schema: &str, name: &str) -> Option<String> {
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    (word(schema) && word(name)).then(|| format!("\"{schema}\".\"{name}\""))
}

/// Data entries of a dump's table of contents: `(schema, name, is_table)`. Any other kind of
/// entry, or a line that does not parse, is refused.
fn parse_toc(listing: &str) -> Option<Vec<(String, String, bool)>> {
    let mut entries = Vec::new();
    for line in listing
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(';'))
    {
        let (_, rest) = line.split_once(';')?;
        let tokens: Vec<&str> = rest.split_whitespace().skip(2).collect();
        let (is_table, tail) = match tokens.as_slice() {
            ["TABLE", "DATA", tail @ ..] => (true, tail),
            ["SEQUENCE", "SET", tail @ ..] => (false, tail),
            _ => return None,
        };
        let [schema, name, _owner] = tail else {
            return None;
        };
        entries.push(((*schema).to_owned(), (*name).to_owned(), is_table));
    }
    Some(entries)
}

/// The tables a dump replaces, if its TOC holds nothing but expected data entries.
fn expected_tables(
    listing: &str,
    allowed: impl Fn(&str, &str, bool) -> bool,
) -> Option<Vec<String>> {
    let mut tables = Vec::new();
    for (schema, name, is_table) in parse_toc(listing)? {
        if !allowed(&schema, &name, is_table) {
            return None;
        }
        if is_table {
            tables.push(quoted(&schema, &name)?);
        }
    }
    Some(tables)
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

impl SupabaseRestoreAdapter {
    pub fn new(
        registry: InstanceRegistry,
        master: MasterKey,
        storage: Arc<dyn FixtureStorage>,
        http: reqwest::Client,
        work_root: PathBuf,
        limits: Limits,
    ) -> Self {
        Self {
            registry,
            master,
            storage,
            http,
            work_root,
            limits,
        }
    }

    /// Remove every work directory a crashed process left behind. Call before the runtime starts.
    pub fn wipe_work_root(work_root: &Path) {
        let _ = std::fs::remove_dir_all(work_root);
    }

    fn dir(&self, work: &RestoreWork) -> PathBuf {
        self.work_root.join(work.id.simple().to_string())
    }

    fn secrets(&self, work: &RestoreWork) -> Result<&InstanceSecrets, RestoreError> {
        self.registry
            .secrets(&work.target_instance)
            .ok_or(RestoreError::Unavailable)
    }

    /// Table names a dump of `file` may restore into `work`'s target.
    async fn tables_of(&self, work: &RestoreWork, file: &str) -> Result<Vec<String>, RestoreError> {
        let secrets = self.secrets(work)?;
        let path = self.dir(work).join(file);
        let args = ["--list".to_owned(), path.to_string_lossy().into_owned()];
        let out = run_tool("pg_restore", &args, &[], b"", TOC_MAX)
            .await
            .map_err(|_| RestoreError::PackageRejected)?;
        let listing = String::from_utf8(out).map_err(|_| RestoreError::PackageRejected)?;
        let tables = if file == AUTH_DUMP {
            expected_tables(&listing, |schema, name, is_table| {
                schema == "auth"
                    && if is_table {
                        AUTH_TABLES.contains(&format!("auth.{name}").as_str())
                    } else {
                        name.ends_with("_seq")
                    }
            })
        } else {
            expected_tables(&listing, |schema, name, _| {
                secrets.app_schemas.iter().any(|s| s == schema)
                    && !BACKUP_OWN_TABLES.contains(&name)
            })
        };
        tables.ok_or(RestoreError::PackageRejected)
    }

    async fn read_json<T: serde::de::DeserializeOwned>(
        &self,
        work: &RestoreWork,
        file: &str,
    ) -> Result<T, RestoreError> {
        let bytes = tokio::fs::read(self.dir(work).join(file))
            .await
            .map_err(|_| RestoreError::Failed)?;
        serde_json::from_slice(&bytes).map_err(|_| RestoreError::Failed)
    }

    /// The object listing (JSON Lines), as decrypted into the work dir.
    async fn read_objects(&self, work: &RestoreWork) -> Result<Vec<StoredObject>, RestoreError> {
        let file = OBJECTS_ENTRY.trim_end_matches(".enc");
        let bytes = tokio::fs::read(self.dir(work).join(file))
            .await
            .map_err(|_| RestoreError::Failed)?;
        parse_jsonl(&bytes).ok_or(RestoreError::Failed)
    }

    #[allow(clippy::too_many_arguments)]
    /// One Storage API call; `Ok` for 2xx, and for 404 when `missing_ok`.
    async fn call(
        &self,
        secrets: &InstanceSecrets,
        method: Method,
        segments: &[&str],
        name: Option<&str>,
        upload: Option<(&str, Vec<u8>)>,
        json_body: Option<Value>,
        missing_ok: bool,
    ) -> Result<(), RestoreError> {
        let url = storage_url(secrets.storage_url.expose(), segments, name)
            .ok_or(RestoreError::Failed)?;
        let key = secrets.service_role_key.expose();
        let mut request = self
            .http
            .request(method, url)
            .bearer_auth(key)
            .header("apikey", key);
        if let Some((content_type, bytes)) = upload {
            request = request
                .header("x-upsert", "true")
                .header("content-type", content_type)
                .body(bytes);
        } else if let Some(body) = json_body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(|_| RestoreError::Failed)?;
        let status = response.status();
        if status.is_success() || (missing_ok && status == reqwest::StatusCode::NOT_FOUND) {
            Ok(())
        } else {
            Err(RestoreError::Failed)
        }
    }

    async fn target_catalog(
        &self,
        secrets: &InstanceSecrets,
    ) -> Result<
        (
            sea_orm::DatabaseConnection,
            crate::package::manifest::Counts,
        ),
        Stage,
    > {
        let db = catalog::connect(secrets.db_url.expose(), catalog::BEGIN_READ_ONLY).await?;
        let (_, counts) = catalog::versions_and_counts(&db, &secrets.app_schemas).await?;
        Ok((db, counts))
    }
}

/// `bucket` object fields the Storage API accepts, without nulls.
fn bucket_body(bucket: &Value) -> Value {
    let mut body = serde_json::Map::new();
    for field in [
        "id",
        "name",
        "public",
        "file_size_limit",
        "allowed_mime_types",
    ] {
        if !bucket[field].is_null() {
            body.insert(field.to_owned(), bucket[field].clone());
        }
    }
    Value::Object(body)
}

fn blob_file(entry: &str) -> &str {
    entry.strip_suffix(".enc").unwrap_or(entry)
}

#[async_trait]
impl RestoreAdapter for SupabaseRestoreAdapter {
    async fn preflight(
        &self,
        target_instance: &str,
        manifest: &Value,
    ) -> Result<PreflightOutcome, RestoreError> {
        let manifest: Manifest =
            serde_json::from_value(manifest.clone()).map_err(|_| RestoreError::PackageRejected)?;
        let secrets = self
            .registry
            .secrets(target_instance)
            .ok_or(RestoreError::Unavailable)?;
        let (db, counts) = self
            .target_catalog(secrets)
            .await
            .map_err(|_| RestoreError::Unavailable)?;
        let (versions, _) = catalog::versions_and_counts(&db, &secrets.app_schemas)
            .await
            .map_err(|_| RestoreError::Unavailable)?;
        let _ = db.close().await;
        let theirs = &manifest.versions;
        let mut mismatches = Vec::new();
        for (name, same) in [
            ("pg_major", theirs.pg_major == versions.pg_major),
            (
                "app_migrations",
                theirs.app_migrations == versions.app_migrations,
            ),
            (
                "auth_schema_version",
                theirs.auth_schema_version == versions.auth_schema_version,
            ),
            (
                "storage_migration",
                theirs.storage_migration == versions.storage_migration,
            ),
            (
                "tables",
                manifest.counts.tables.keys().eq(counts.tables.keys()),
            ),
        ] {
            if !same {
                mismatches.push(name);
            }
        }
        let passed = mismatches.is_empty();
        Ok(PreflightOutcome {
            passed,
            reason_code: (!passed).then(|| "INCOMPATIBLE_TARGET".to_owned()),
            report: json!({ "current_counts": counts, "mismatches": mismatches }),
        })
    }

    async fn open(
        &self,
        work: &RestoreWork,
        package: &StorageKey,
        sha256: &str,
    ) -> Result<(), RestoreError> {
        let file = self
            .storage
            .open_file(package)
            .await
            .map_err(|_| RestoreError::Failed)?;
        let dir = self.dir(work);
        create_dir_private(&self.work_root, true).map_err(|_| RestoreError::Failed)?;
        let (master, limits, expected) = (self.master.clone(), self.limits, sha256.to_owned());
        let decrypted = tokio::task::spawn_blocking({
            let dir = dir.clone();
            move || -> Result<(), RestoreError> {
                use std::io::{Read, Seek};
                let mut file = file;
                let mut hasher = Sha256::new();
                let mut buf = [0_u8; 64 * 1024];
                loop {
                    let n = file.read(&mut buf).map_err(|_| RestoreError::Failed)?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                }
                if hex::encode(hasher.finalize()) != expected {
                    return Err(RestoreError::ChecksumMismatch);
                }
                file.rewind().map_err(|_| RestoreError::Failed)?;
                let mut opened = open_package(file, &master, &limits)
                    .map_err(|_| RestoreError::PackageRejected)?;
                opened
                    .verify_all()
                    .map_err(|_| RestoreError::PackageRejected)?;
                decrypt_opened(&mut opened, &dir).map_err(|_| RestoreError::Failed)
            }
        })
        .await
        .map_err(|_| RestoreError::Failed)?;
        let checked = match decrypted {
            Ok(()) => self
                .tables_of(work, DATABASE_DUMP)
                .await
                .and(self.tables_of(work, AUTH_DUMP).await),
            Err(error) => Err(error),
        };
        match checked {
            Ok(_) => Ok(()),
            Err(error) => {
                self.close(work).await;
                Err(error)
            }
        }
    }

    async fn apply_db(&self, work: &RestoreWork) -> Result<(), RestoreError> {
        let secrets = self.secrets(work)?;
        let env = pg_env(secrets.db_url.expose()).ok_or(RestoreError::Unavailable)?;
        let mut tables = self.tables_of(work, DATABASE_DUMP).await?;
        tables.extend(self.tables_of(work, AUTH_DUMP).await?);
        // Replica role: no FK or trigger checks while the tables are replaced; the whole script
        // runs in one transaction, so any error leaves the target as it was.
        let mut dumps = Vec::with_capacity(2);
        for file in [DATABASE_DUMP, AUTH_DUMP] {
            let path = self.dir(work).join(file).to_string_lossy().into_owned();
            let args = [
                "--data-only".to_owned(),
                "--no-owner".to_owned(),
                "-f".to_owned(),
                "-".to_owned(),
                path,
            ];
            let sql = run_tool("pg_restore", &args, &[], b"", SQL_MAX)
                .await
                .map_err(|_| RestoreError::Failed)?;
            dumps.push(sql);
        }
        let script = restore_script(&tables, dumps);
        let args = [
            "-X",
            "-q",
            "--single-transaction",
            "-v",
            "ON_ERROR_STOP=1",
            "-f",
            "-",
        ]
        .map(str::to_owned);
        run_tool("psql", &args, &env, &script, TOC_MAX)
            .await
            .map(|_| ())
            .map_err(|_| RestoreError::Failed)
    }

    async fn apply_storage(&self, work: &RestoreWork) -> Result<StorageApplied, RestoreError> {
        let secrets = self.secrets(work)?;
        let buckets: Vec<Value> = self.read_json(work, BUCKETS_JSON).await?;
        let objects = self.read_objects(work).await?;
        let (db, _) = self
            .target_catalog(secrets)
            .await
            .map_err(|_| RestoreError::Failed)?;
        let have_buckets = catalog::buckets(&db)
            .await
            .map_err(|_| RestoreError::Failed)?;
        let have_objects = catalog::objects(&db)
            .await
            .map_err(|_| RestoreError::Failed)?;
        let _ = db.close().await;
        let wanted: HashSet<(&str, &str)> = objects
            .iter()
            .filter(|o| o.blob.is_some())
            .map(|o| (o.bucket.as_str(), o.name.as_str()))
            .collect();
        let want_ids: HashSet<&str> = buckets.iter().filter_map(|b| b["id"].as_str()).collect();
        let have_ids: HashSet<&str> = have_buckets
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["id"].as_str())
            .collect();
        // Objects and buckets the package does not have go first (never `/empty`: it is async).
        for o in have_objects
            .iter()
            .filter(|o| !wanted.contains(&(o.bucket.as_str(), o.name.as_str())))
        {
            self.call(
                secrets,
                Method::DELETE,
                &["object", &o.bucket],
                Some(&o.name),
                None,
                None,
                true,
            )
            .await?;
        }
        for id in have_ids.iter().filter(|id| !want_ids.contains(*id)) {
            self.call(
                secrets,
                Method::DELETE,
                &["bucket", id],
                None,
                None,
                None,
                true,
            )
            .await?;
        }
        for bucket in &buckets {
            let id = bucket["id"].as_str().ok_or(RestoreError::Failed)?;
            if have_ids.contains(id) {
                self.call(
                    secrets,
                    Method::PUT,
                    &["bucket", id],
                    None,
                    None,
                    Some(bucket_body(bucket)),
                    false,
                )
                .await?;
            } else {
                self.call(
                    secrets,
                    Method::POST,
                    &["bucket"],
                    None,
                    None,
                    Some(bucket_body(bucket)),
                    false,
                )
                .await?;
            }
        }
        let mut restored = 0_u32;
        for object in &objects {
            let Some(blob) = &object.blob else { continue };
            let bytes = tokio::fs::read(self.dir(work).join(blob_file(blob)))
                .await
                .map_err(|_| RestoreError::Failed)?;
            let content_type = object
                .mimetype
                .as_deref()
                .unwrap_or("application/octet-stream");
            self.call(
                secrets,
                Method::POST,
                &["object", &object.bucket],
                Some(&object.name),
                Some((content_type, bytes)),
                None,
                false,
            )
            .await?;
            restored += 1;
        }
        Ok(StorageApplied { restored })
    }

    async fn verify(&self, work: &RestoreWork) -> Result<(), RestoreError> {
        let secrets = self.secrets(work)?;
        let manifest: Manifest = {
            let bytes = tokio::fs::read(self.dir(work).join("manifest.json"))
                .await
                .map_err(|_| RestoreError::Failed)?;
            serde_json::from_slice(&bytes).map_err(|_| RestoreError::Failed)?
        };
        let buckets: Vec<Value> = self.read_json(work, BUCKETS_JSON).await?;
        let objects = self.read_objects(work).await?;
        let (db, counts) = self
            .target_catalog(secrets)
            .await
            .map_err(|_| RestoreError::Failed)?;
        let have_buckets = catalog::buckets(&db)
            .await
            .map_err(|_| RestoreError::Failed)?;
        let have_objects = catalog::objects(&db)
            .await
            .map_err(|_| RestoreError::Failed)?;
        let _ = db.close().await;
        let want_ids: BTreeSet<&str> = buckets.iter().filter_map(|b| b["id"].as_str()).collect();
        let have_ids: BTreeSet<&str> = have_buckets
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["id"].as_str())
            .collect();
        let wanted: BTreeSet<(&str, &str)> = objects
            .iter()
            .filter(|o| o.blob.is_some())
            .map(|o| (o.bucket.as_str(), o.name.as_str()))
            .collect();
        let have: BTreeSet<(&str, &str)> = have_objects
            .iter()
            .map(|o| (o.bucket.as_str(), o.name.as_str()))
            .collect();
        if counts.tables != manifest.counts.tables
            || counts.auth_users != manifest.counts.auth_users
            || want_ids != have_ids
            || wanted != have
        {
            return Err(RestoreError::Failed);
        }
        // Names, sizes and content of every object come back through the API.
        let key = secrets.service_role_key.expose();
        for object in objects.iter().filter(|o| o.blob.is_some()) {
            let blob = object.blob.as_deref().unwrap_or_default();
            let expected = tokio::fs::read(self.dir(work).join(blob_file(blob)))
                .await
                .map_err(|_| RestoreError::Failed)?;
            let url = storage_url(
                secrets.storage_url.expose(),
                &["object", "authenticated", &object.bucket],
                Some(&object.name),
            )
            .ok_or(RestoreError::Failed)?;
            let response = self
                .http
                .get(url)
                .bearer_auth(key)
                .header("apikey", key)
                .send()
                .await;
            let body = match response {
                Ok(r) if r.status().is_success() => {
                    r.bytes().await.map_err(|_| RestoreError::Failed)?
                }
                _ => return Err(RestoreError::Failed),
            };
            if body.len() != expected.len() || sha256_hex(&body) != sha256_hex(&expected) {
                return Err(RestoreError::Failed);
            }
        }
        Ok(())
    }

    async fn close(&self, work: &RestoreWork) {
        let _ = tokio::fs::remove_dir_all(self.dir(work)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Golden: NIST SHA-256 vector, lowercase hex, one-shot and streaming forms.
    #[test]
    fn sha256_hex_matches_the_nist_vector() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn streaming_sha256_hex_matches_the_nist_vector() {
        let mut hasher = Sha256::new();
        hasher.update(b"a");
        hasher.update(b"bc");
        assert_eq!(hex::encode(hasher.finalize()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    const LISTING: &str =
        ";\n; Archive created\n;\n3924; 0 16452 TABLE DATA auth users supabase_auth_admin\n\
        3925; 0 16453 SEQUENCE SET auth refresh_tokens_id_seq supabase_auth_admin\n";

    #[test]
    fn toc_keeps_only_table_data_and_sequence_sets() {
        let entries = parse_toc(LISTING).unwrap();
        assert_eq!(
            entries,
            [
                ("auth".to_owned(), "users".to_owned(), true),
                ("auth".to_owned(), "refresh_tokens_id_seq".to_owned(), false),
            ]
        );
    }

    #[test]
    fn toc_refuses_everything_else() {
        for line in [
            "1; 0 1 FUNCTION public evil() owner",
            "2; 0 2 TRIGGER public t owner",
            "3; 0 3 EXTENSION - pg_stat owner",
            "4; 0 4 TABLE public t owner",
            "5; 0 5 TABLE DATA public two words owner",
            "6; 0 6 SCHEMA - public owner",
            "garbage without semicolon",
        ] {
            assert!(parse_toc(line).is_none(), "{line}");
        }
    }

    #[test]
    fn expected_tables_enforces_the_allowlist_and_quotes() {
        let allow = |schema: &str, name: &str, _| schema == "auth" && name != "evil";
        assert_eq!(
            expected_tables(LISTING, allow).unwrap(),
            ["\"auth\".\"users\""]
        );
        let deny = |_: &str, name: &str, _| name != "users";
        assert!(expected_tables(LISTING, deny).is_none());
        let odd = "1; 0 1 TABLE DATA public a\"b owner";
        assert!(expected_tables(odd, |_, _, _| true).is_none());
    }

    #[test]
    fn restore_invalidation_sql_covers_oauth_tables_only() {
        let sql = RESTORE_CREDENTIAL_INVALIDATION;
        for (table, column) in [
            ("oauth_authorization_codes", "used_at"),
            ("oauth_access_tokens", "revoked_at"),
            ("oauth_refresh_tokens", "revoked_at"),
        ] {
            assert!(sql.contains(&format!("IF to_regclass('public.{table}') IS NOT NULL THEN")));
            assert!(sql.contains(&format!(
                "UPDATE public.{table} SET {column} = NOW() WHERE {column} IS NULL;"
            )));
        }
        assert_eq!(sql.matches("to_regclass").count(), 3);
        assert_eq!(sql.matches("UPDATE").count(), 3);
        assert!(!sql.contains("mcp_credentials"));
        assert!(!sql.contains("oauth_clients"));
    }

    #[test]
    fn restore_script_invalidates_after_the_data_load() {
        let script = restore_script(
            &["\"public\".\"t\"".to_string()],
            vec![b"COPY one;\n".to_vec(), b"COPY two;\n".to_vec()],
        );
        let script = String::from_utf8(script).unwrap();
        let load = script.find("COPY two;").unwrap();
        let invalidate = script.find("oauth_authorization_codes").unwrap();
        assert!(script.starts_with("SET LOCAL session_replication_role = replica;"));
        assert!(load < invalidate, "invalidation runs after every dump is loaded");
        assert!(script.ends_with(RESTORE_CREDENTIAL_INVALIDATION));
    }

    #[test]
    fn bucket_body_drops_nulls() {
        let bucket = json!({"id": "a", "name": "a", "public": false, "file_size_limit": null, "allowed_mime_types": null});
        assert_eq!(
            bucket_body(&bucket),
            json!({"id": "a", "name": "a", "public": false})
        );
    }
}
