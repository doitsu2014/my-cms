//! `PgStorageCaptureAdapter` (R3, R4, R5): one encrypted package of an instance.
//!
//! Consistency: the database parts come from one exported snapshot (a SERIALIZABLE, READ ONLY,
//! DEFERRABLE transaction held open while `pg_dump --snapshot` runs); Storage objects are read
//! afterwards and reconciled against the snapshot's listing, so a changed or deleted object is
//! flagged, not hidden. Nothing here logs a secret; failures carry only a stage name.

use std::io::Read;
use std::sync::Arc;

use async_trait::async_trait;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::catalog::{self, Stage};
use super::{
    encode_jsonl, pg_env, run_tool, storage_url, StoredObject, AUTH_TABLES, BACKUP_OWN_TABLES,
    CONSISTENCY, OBJECTS_ENTRY,
};
use crate::domain::clock::Clock;
use crate::domain::instance::{InstanceRegistry, InstanceSecrets};
use crate::package::crypto::MasterKey;
use crate::package::manifest::{Counts, FlaggedObject, ManifestMeta, SourceInfo};
use crate::package::{open_package, Limits, PackageWriter};
use crate::ports::capture::{
    CaptureAdapter, CaptureContext, CaptureError, CaptureOutcome, PackageInfo,
};
use crate::ports::fixture_storage::FixtureStorage;
use crate::ports::job_store::{ComponentName, ComponentOutcome, ComponentState, Components};

/// Per-entry cost beyond the payload: seal overhead plus ZIP headers.
const ENTRY_OVERHEAD: u64 = 28 + 1024;
/// Room kept for the manifest, its tag and `RESTORE.md`.
const TAIL_RESERVE: u64 = 1024 * 1024;
/// Manifest reason for an object that was listed in the snapshot but is gone when read.
const DELETED_DURING_CAPTURE: &str = "deleted_during_capture";

pub struct PgStorageCaptureAdapter {
    registry: InstanceRegistry,
    master: MasterKey,
    storage: Arc<dyn FixtureStorage>,
    http: reqwest::Client,
    clock: Arc<dyn Clock>,
    max_objects: u64,
}

impl std::fmt::Debug for PgStorageCaptureAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PgStorageCaptureAdapter")
            .finish_non_exhaustive()
    }
}

impl PgStorageCaptureAdapter {
    pub fn new(
        registry: InstanceRegistry,
        master: MasterKey,
        storage: Arc<dyn FixtureStorage>,
        http: reqwest::Client,
        clock: Arc<dyn Clock>,
        max_objects: u64,
    ) -> Self {
        Self {
            registry,
            master,
            storage,
            http,
            clock,
            max_objects,
        }
    }

    async fn run(&self, ctx: &CaptureContext) -> Result<CaptureOutcome, Stage> {
        let instance = self.registry.get(&ctx.instance_id).ok_or("instance")?;
        let secrets = self.registry.secrets(&ctx.instance_id).ok_or("instance")?;
        let env = pg_env(secrets.db_url.expose()).ok_or("db_url")?;
        let file = self
            .storage
            .create_file(&ctx.storage_key)
            .await
            .map_err(|_| "create_file")?;
        let budget = file.max_bytes.saturating_sub(TAIL_RESERVE);
        let mut used = 0_u64;
        let mut writer =
            PackageWriter::new(file.file, Uuid::new_v4(), &self.master).map_err(|_| "writer")?;

        let db = catalog::connect(secrets.db_url.expose(), catalog::BEGIN_SNAPSHOT).await?;
        let snapshot = catalog::scalar(&db, "SELECT pg_export_snapshot()").await?;
        let (versions, counts) = catalog::versions_and_counts(&db, &secrets.app_schemas).await?;
        if counts.storage_objects > self.max_objects {
            return Err("too_many_objects");
        }
        let buckets = catalog::buckets(&db).await?;
        let mut objects = catalog::objects(&db).await?;
        check_storage(&self.http, secrets).await?;

        let snapshot_arg = format!("--snapshot={snapshot}");
        let mut database = vec![
            "--format=custom".to_owned(),
            "--data-only".to_owned(),
            snapshot_arg.clone(),
        ];
        for schema in &secrets.app_schemas {
            database.push(format!("--schema={schema}"));
        }
        for table in BACKUP_OWN_TABLES {
            database.push(format!("--exclude-table=*.{table}"));
        }
        let mut auth = vec![
            "--format=custom".to_owned(),
            "--data-only".to_owned(),
            snapshot_arg,
        ];
        auth.extend(AUTH_TABLES.iter().map(|t| format!("--table={t}")));
        for (name, entry, args) in [
            ("database", "database.dump.enc", database),
            ("auth", "auth.dump.enc", auth),
        ] {
            let dump = run_tool("pg_dump", &args, &env, b"", budget)
                .await
                .map_err(|_| "pg_dump")?;
            add(&mut writer, &mut used, budget, name, entry, &dump)?;
        }
        // The snapshot only has to outlive the dumps.
        let _ = db.close().await;

        let mut flagged = Vec::new();
        for (index, object) in objects.iter_mut().enumerate() {
            let room = budget.saturating_sub(used);
            match fetch_object(&self.http, secrets, object, room).await? {
                Fetched::Bytes(bytes) => {
                    let entry = format!("storage/blobs/{index}.enc");
                    add(
                        &mut writer,
                        &mut used,
                        budget,
                        "storage_blob",
                        &entry,
                        &bytes,
                    )?;
                    object.blob = Some(entry);
                }
                Fetched::Flag(reason) => flagged.push(FlaggedObject {
                    bucket: object.bucket.clone(),
                    name: object.name.clone(),
                    reason: reason.to_owned(),
                }),
            }
        }
        let listing = encode_jsonl(&objects).map_err(|_| "objects")?;
        add(
            &mut writer,
            &mut used,
            budget,
            "storage_objects",
            OBJECTS_ENTRY,
            &listing,
        )?;
        let buckets_json = serde_json::to_vec(&buckets).map_err(|_| "buckets")?;
        add(
            &mut writer,
            &mut used,
            budget,
            "storage_buckets",
            "storage/buckets.json.enc",
            &buckets_json,
        )?;

        let counts = Counts {
            storage_buckets: buckets.as_array().map_or(0, |b| b.len() as u64),
            storage_objects: objects.len() as u64,
            ..counts
        };
        let flagged_count = u32::try_from(flagged.len()).unwrap_or(u32::MAX);
        let meta = ManifestMeta {
            created_at: self.clock.now(),
            source: SourceInfo {
                instance_id: instance.id.clone(),
                label: instance.label.clone(),
                environment: instance.environment.as_str().to_owned(),
            },
            versions,
            consistency: CONSISTENCY.to_owned(),
            counts,
            flagged_objects: flagged,
        };
        let out = writer.finish(meta).map_err(|_| "finish")?;
        out.sync_all().map_err(|_| "sync")?;
        drop(out);

        let package = self.verify_written(ctx, file.max_bytes).await?;
        let mut storage =
            ComponentState::new(ComponentName::Storage, ComponentOutcome::Captured, None);
        if flagged_count > 0 {
            storage.state = ComponentOutcome::Flagged;
            storage.reason_code = Some("OBJECTS_FLAGGED".to_owned());
            storage.count = Some(flagged_count);
        }
        Ok(CaptureOutcome {
            components: Components(vec![
                ComponentState::new(ComponentName::Database, ComponentOutcome::Captured, None),
                ComponentState::new(ComponentName::Auth, ComponentOutcome::Captured, None),
                storage,
            ]),
            package: Some(package),
        })
    }

    /// Re-read the written ZIP: structure, tag, every checksum and decryption; then hash it.
    async fn verify_written(
        &self,
        ctx: &CaptureContext,
        max_bytes: u64,
    ) -> Result<PackageInfo, Stage> {
        let limits = Limits::for_budget(max_bytes, self.max_objects);
        let file = self
            .storage
            .open_file(&ctx.storage_key)
            .await
            .map_err(|_| "reopen")?;
        let mut opened = open_package(file, &self.master, &limits).map_err(|_| "verify")?;
        opened.verify_all().map_err(|_| "verify")?;
        let manifest = serde_json::to_value(opened.manifest()).map_err(|_| "manifest")?;
        let mut file = self
            .storage
            .open_file(&ctx.storage_key)
            .await
            .map_err(|_| "reopen")?;
        let mut hasher = Sha256::new();
        let mut buf = [0_u8; 64 * 1024];
        let mut bytes = 0_u64;
        loop {
            let n = file.read(&mut buf).map_err(|_| "hash")?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            bytes += n as u64;
        }
        Ok(PackageInfo {
            sha256: format!("{:x}", hasher.finalize()),
            bytes,
            manifest,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Fetched {
    Bytes(Vec<u8>),
    Flag(&'static str),
}

/// One object through the Storage API. A missing, resized or re-tagged object is flagged;
/// any other failure fails the capture (the instance is unreachable, not the object changed).
async fn fetch_object(
    http: &reqwest::Client,
    secrets: &InstanceSecrets,
    object: &StoredObject,
    room: u64,
) -> Result<Fetched, Stage> {
    let room = room.saturating_sub(ENTRY_OVERHEAD);
    let url = storage_url(
        secrets.storage_url.expose(),
        &["object", "authenticated", &object.bucket],
        Some(&object.name),
    )
    .ok_or("storage_url")?;
    let key = secrets.service_role_key.expose();
    let mut response = http
        .get(url)
        .bearer_auth(key)
        .header("apikey", key)
        .send()
        .await
        .map_err(|_| "storage_get")?;
    let status = response.status();
    if is_gone(status, &mut response).await {
        return Ok(Fetched::Flag(DELETED_DURING_CAPTURE));
    }
    if !status.is_success() {
        return Err("storage_get");
    }
    if response.content_length().is_some_and(|len| len > room) {
        return Ok(Fetched::Flag("TOO_LARGE"));
    }
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim_matches('"').to_owned());
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "storage_get")? {
        if body.len() as u64 + chunk.len() as u64 > room {
            return Ok(Fetched::Flag("TOO_LARGE"));
        }
        body.extend_from_slice(&chunk);
    }
    if object.size.is_some_and(|size| size != body.len() as u64) {
        return Ok(Fetched::Flag("SIZE_CHANGED"));
    }
    let listed = object.etag.as_deref().map(|e| e.trim_matches('"'));
    if matches!((listed, etag.as_deref()), (Some(a), Some(b)) if a != b) {
        return Ok(Fetched::Flag("ETAG_CHANGED"));
    }
    Ok(Fetched::Bytes(body))
}

/// Is the Storage API reachable? One cheap call before any dump, so an outage fails the backup
/// even for an instance with no objects (no object GET would ever notice it).
async fn check_storage(http: &reqwest::Client, secrets: &InstanceSecrets) -> Result<(), Stage> {
    let url = storage_url(secrets.storage_url.expose(), &["bucket"], None).ok_or("storage_url")?;
    let key = secrets.service_role_key.expose();
    let response = http
        .get(url)
        .bearer_auth(key)
        .header("apikey", key)
        .send()
        .await
        .map_err(|_| "storage_get")?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err("storage_get")
    }
}

/// A failure at the Storage stage is an outage; every other stage is a plain capture failure.
fn classify(stage: Stage) -> CaptureError {
    if stage == "storage_get" {
        CaptureError::StorageUnavailable
    } else {
        CaptureError::Failed
    }
}

/// Storage API v1.60.2 answers a missing object with HTTP 400 and `{"statusCode":"404",
/// "error":"not_found"}`; other versions answer 404. Any other 400 (an invalid key, say) is a
/// real error and must fail the capture, not be dropped as a warning.
async fn is_gone(status: reqwest::StatusCode, response: &mut reqwest::Response) -> bool {
    if status == reqwest::StatusCode::NOT_FOUND {
        return true;
    }
    if status != reqwest::StatusCode::BAD_REQUEST {
        return false;
    }
    // An error body is small: the first chunk is enough.
    let Ok(Some(chunk)) = response.chunk().await else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&chunk).is_ok_and(|v| {
        v["statusCode"].as_str() == Some("404") || v["error"].as_str() == Some("not_found")
    })
}

/// Seal `plain` into the package if it fits the budget.
fn add(
    writer: &mut PackageWriter<std::fs::File>,
    used: &mut u64,
    budget: u64,
    name: &str,
    entry: &str,
    plain: &[u8],
) -> Result<(), Stage> {
    *used += plain.len() as u64 + ENTRY_OVERHEAD;
    if *used > budget {
        return Err("too_large");
    }
    writer
        .add_component(name, entry, plain)
        .map_err(|_| "add_component")
}

#[async_trait]
impl CaptureAdapter for PgStorageCaptureAdapter {
    async fn capture(&self, ctx: &CaptureContext) -> Result<CaptureOutcome, CaptureError> {
        match self.run(ctx).await {
            Ok(outcome) => Ok(outcome),
            Err(stage) => {
                tracing::warn!(stage, job_id = %ctx.job_id, "backup capture failed");
                // The partial file is useless; the allocation release would remove it anyway.
                let _ = self.storage.delete(&ctx.storage_key).await;
                Err(classify(stage))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{header, StatusCode};
    use axum::Router;

    /// A Storage API stub on a free port that answers every GET the same way.
    async fn stub(status: StatusCode, body: &'static str, etag: &'static str) -> String {
        let app =
            Router::new().fallback(move || async move { (status, [(header::ETAG, etag)], body) });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/storage/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    fn secrets(storage_url: &str) -> InstanceSecrets {
        use crate::domain::instance::Secret;
        InstanceSecrets {
            db_url: Secret::new("postgres://u@h/d".to_owned()),
            storage_url: Secret::new(storage_url.to_owned()),
            service_role_key: Secret::new("key".to_owned()),
            app_schemas: vec![],
        }
    }

    fn object(size: Option<u64>, etag: Option<&str>) -> StoredObject {
        StoredObject {
            bucket: "b".into(),
            name: "n.bin".into(),
            size,
            mimetype: None,
            etag: etag.map(str::to_owned),
            blob: None,
        }
    }

    async fn fetch(
        status: StatusCode,
        body: &'static str,
        obj: &StoredObject,
    ) -> Result<Fetched, Stage> {
        let url = stub(status, body, "\"abc\"").await;
        fetch_object(&reqwest::Client::new(), &secrets(&url), obj, 1 << 20).await
    }

    #[tokio::test]
    async fn a_deleted_object_is_flagged_whichever_way_storage_says_so() {
        let o = object(Some(3), None);
        let flagged = Ok(Fetched::Flag("deleted_during_capture"));
        // Storage API v1.60.2: HTTP 400 with a 404 body for a missing object.
        let gone = r#"{"statusCode":"404","error":"not_found","message":"Object not found"}"#;
        assert_eq!(fetch(StatusCode::BAD_REQUEST, gone, &o).await, flagged);
        assert_eq!(fetch(StatusCode::NOT_FOUND, "{}", &o).await, flagged);
    }

    #[tokio::test]
    async fn any_other_storage_error_fails_the_capture() {
        let o = object(Some(3), None);
        let bad = r#"{"statusCode":"400","error":"invalid_key"}"#;
        assert_eq!(
            fetch(StatusCode::BAD_REQUEST, bad, &o).await,
            Err("storage_get")
        );
        assert_eq!(
            fetch(StatusCode::BAD_REQUEST, "not json", &o).await,
            Err("storage_get")
        );
        assert_eq!(
            fetch(StatusCode::INTERNAL_SERVER_ERROR, "boom", &o).await,
            Err("storage_get")
        );
    }

    #[tokio::test]
    async fn a_changed_object_is_still_flagged() {
        assert_eq!(
            fetch(StatusCode::OK, "abc", &object(Some(99), None)).await,
            Ok(Fetched::Flag("SIZE_CHANGED"))
        );
        assert_eq!(
            fetch(StatusCode::OK, "abc", &object(Some(3), Some("zzz"))).await,
            Ok(Fetched::Flag("ETAG_CHANGED"))
        );
        assert_eq!(
            fetch(StatusCode::OK, "abc", &object(Some(3), Some("abc"))).await,
            Ok(Fetched::Bytes(b"abc".to_vec()))
        );
    }

    #[test]
    fn only_a_storage_stage_means_storage_unavailable() {
        assert_eq!(classify("storage_get"), CaptureError::StorageUnavailable);
        for stage in ["pg_dump", "db_url", "verify", "too_large", "create_file"] {
            assert_eq!(classify(stage), CaptureError::Failed, "{stage}");
        }
    }

    /// AC8 with zero objects: no object GET happens, so the probe is what sees the outage.
    #[tokio::test]
    async fn the_storage_probe_sees_an_outage_without_any_object() {
        let http = reqwest::Client::new();
        let up = stub(StatusCode::OK, "[]", "").await;
        assert_eq!(check_storage(&http, &secrets(&up)).await, Ok(()));
        let broken = stub(StatusCode::INTERNAL_SERVER_ERROR, "boom", "").await;
        assert_eq!(
            check_storage(&http, &secrets(&broken)).await,
            Err("storage_get")
        );
        let closed = secrets("http://127.0.0.1:1/storage/v1");
        assert_eq!(check_storage(&http, &closed).await, Err("storage_get"));
    }
}
