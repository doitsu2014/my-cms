//! AC17 and AC18 against a real Supabase stack (PostgreSQL 15 + Storage API): a package captured
//! by the capture adapter is restored by the restore adapter and the target matches it again; a
//! failing database step leaves the target as it was. A captured package that was downloaded and
//! uploaded in parts passes the preflight of the same stack.
//!
//! Opt-in (`-- --ignored`), same environment as `real_capture.rs`. A restore replaces the whole
//! app-schema and auth content of the stack: use a throwaway stack.

use std::sync::Arc;

use sea_orm::{ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement};
use uuid::Uuid;

use super::fs_support::{ledger_row, FakeLedger, TempDir};
use super::real_capture::{
    put_object, registry, registry_as, stack, Stack, MASTER_B64, STACK_LOCK,
};
use crate::domain::clock::SystemClock;
use crate::handlers::test_support::{get, send};
use crate::handlers::upload_test_support::{Rig as UploadRig, TARGET};
use crate::infra::fs_fixture_storage::FsFixtureStorage;
use crate::infra::supabase::pg_capture::PgStorageCaptureAdapter;
use crate::infra::supabase::pg_restore::SupabaseRestoreAdapter;
use crate::infra::supabase::storage_url;
use crate::package::testkit::ring_of;
use crate::package::Limits;
use crate::ports::allocation_store::{AllocationState, AllocationStore};
use crate::ports::capture::{CaptureAdapter, CaptureContext, PackageInfo};
use crate::ports::fixture_storage::{FixtureStorage, StorageKey};
use crate::ports::package_store::{NewPackage, PackageKind};
use crate::ports::restore::{RestoreAdapter, RestoreWork};

const CANARY: &str = "CANARY-RESTORE-5d1e";

struct Rig {
    s: Stack,
    db: DatabaseConnection,
    http: reqwest::Client,
    capture: PgStorageCaptureAdapter,
    restore: SupabaseRestoreAdapter,
    work_root: std::path::PathBuf,
    ids: [Uuid; 2],
    _dirs: (TempDir, TempDir),
}

async fn rig(s: Stack) -> Rig {
    let files = TempDir::new("real-restore-files");
    let work = TempDir::new("real-restore-work");
    let ids = [Uuid::new_v4(), Uuid::new_v4()];
    let ledger = FakeLedger::with(
        ids.iter()
            .map(|id| ledger_row(*id, AllocationState::Registered, 64 << 20))
            .collect(),
    );
    let storage: Arc<dyn FixtureStorage> =
        Arc::new(FsFixtureStorage::open(&files.root(), ledger).unwrap());
    let keys = ring_of("it-key", MASTER_B64);
    let http = reqwest::Client::new();
    let capture = PgStorageCaptureAdapter::new(
        registry(&s),
        keys.clone(),
        storage.clone(),
        http.clone(),
        Arc::new(SystemClock),
        1000,
    );
    let work_root = work.root().join("w");
    let restore = SupabaseRestoreAdapter::new(
        registry(&s),
        keys,
        storage,
        http.clone(),
        work_root.clone(),
        Limits::for_budget(64 << 20, 1000),
    );
    let db = Database::connect(&s.db_url).await.unwrap();
    Rig {
        s,
        db,
        http,
        capture,
        restore,
        work_root,
        ids,
        _dirs: (files, work),
    }
}

impl Rig {
    async fn sql(&self, sql: &str) {
        self.db
            .execute_unprepared(sql)
            .await
            .unwrap_or_else(|e| panic!("sql failed: {sql}: {e}"));
    }

    async fn rows(&self, table: &str) -> Vec<(i32, String)> {
        let sql = format!("SELECT id, body FROM public.{table} ORDER BY id");
        let rows = self
            .db
            .query_all(Statement::from_string(DatabaseBackend::Postgres, sql))
            .await
            .unwrap();
        rows.iter()
            .map(|r| (r.try_get("", "id").unwrap(), r.try_get("", "body").unwrap()))
            .collect()
    }

    async fn capture(&self, which: usize) -> PackageInfo {
        let outcome = self
            .capture
            .capture(&CaptureContext {
                job_id: Uuid::new_v4(),
                instance_id: "it".into(),
                correlation_id: "corr".into(),
                storage_key: StorageKey::from_allocation_id(self.ids[which]),
            })
            .await
            .expect("capture");
        outcome.package.expect("package")
    }

    fn object_url(&self, bucket: &str, name: &str, public_path: bool) -> reqwest::Url {
        let kind = if public_path { "authenticated" } else { "" };
        let segments: Vec<&str> = ["object", kind, bucket]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        storage_url(&self.s.storage_url, &segments, Some(name)).unwrap()
    }

    /// `None` when the object does not exist.
    async fn get_object(&self, bucket: &str, name: &str) -> Option<Vec<u8>> {
        let r = self
            .http
            .get(self.object_url(bucket, name, true))
            .bearer_auth(&self.s.key)
            .header("apikey", &self.s.key)
            .send()
            .await
            .unwrap();
        r.status()
            .is_success()
            .then_some(r.bytes().await.unwrap().to_vec())
    }

    async fn delete_object(&self, bucket: &str, name: &str) {
        self.http
            .delete(self.object_url(bucket, name, false))
            .bearer_auth(&self.s.key)
            .send()
            .await
            .unwrap();
    }

    async fn create_bucket(&self, bucket: &str) {
        let r = self
            .http
            .post(format!("{}/bucket", self.s.storage_url))
            .bearer_auth(&self.s.key)
            .json(&serde_json::json!({"id": bucket, "name": bucket, "public": false}))
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "bucket: {}", r.status());
    }

    async fn delete_bucket(&self, bucket: &str) {
        self.http
            .delete(format!("{}/bucket/{bucket}", self.s.storage_url))
            .bearer_auth(&self.s.key)
            .send()
            .await
            .unwrap();
    }

    fn work(&self) -> RestoreWork {
        RestoreWork {
            id: Uuid::new_v4(),
            target_instance: "it".into(),
        }
    }
}

#[tokio::test]
#[ignore = "needs a local Supabase stack, see module docs"]
async fn ac17_restore_brings_the_target_back_to_the_captured_state() {
    let Some(s) = stack() else { return };
    let _stack = STACK_LOCK.lock().await;
    let r = rig(s).await;
    let table = format!("it_rt_{}", Uuid::new_v4().simple());
    let bucket = format!("it-rt-{}", &Uuid::new_v4().simple().to_string()[..12]);
    r.sql(&format!(
        "CREATE TABLE public.{table}(id int primary key, body text); \
         INSERT INTO public.{table} VALUES (1,'{CANARY}'),(2,'two'),(3,'three')"
    ))
    .await;
    r.create_bucket(&bucket).await;
    put_object(&r.http, &r.s, &bucket, "keep.bin", b"keep-original").await;
    put_object(&r.http, &r.s, &bucket, "dir/gone later.bin", b"later").await;
    let original = r.rows(&table).await;
    let package = r.capture(0).await;

    // The target drifts away from the package in the database and in Storage.
    r.sql(&format!(
        "UPDATE public.{table} SET body = 'changed' WHERE id = 1; \
         DELETE FROM public.{table} WHERE id = 2; INSERT INTO public.{table} VALUES (9,'extra')"
    ))
    .await;
    r.delete_object(&bucket, "dir/gone later.bin").await;
    put_object(&r.http, &r.s, &bucket, "extra.bin", b"extra").await;
    put_object(&r.http, &r.s, &bucket, "keep.bin", b"CHANGED-bytes").await;
    let drifted = r.rows(&table).await;

    let key = StorageKey::from_allocation_id(r.ids[0]);
    let work = r.work();
    let steps = async {
        let verdict = r
            .restore
            .preflight("it", &package.manifest)
            .await
            .map_err(|_| "preflight")?;
        if !verdict.passed {
            return Err("preflight verdict");
        }
        r.restore
            .open(&work, &key, &package.sha256)
            .await
            .map_err(|_| "open")?;
        r.restore.apply_db(&work).await.map_err(|_| "apply_db")?;
        r.restore
            .apply_storage(&work)
            .await
            .map_err(|_| "apply_storage")?;
        r.restore.verify(&work).await.map_err(|_| "verify")
    }
    .await;
    r.restore.close(&work).await;

    let restored = r.rows(&table).await;
    let keep = r.get_object(&bucket, "keep.bin").await;
    let later = r.get_object(&bucket, "dir/gone later.bin").await;
    let extra = r.get_object(&bucket, "extra.bin").await;
    for name in ["keep.bin", "dir/gone later.bin", "extra.bin"] {
        r.delete_object(&bucket, name).await;
    }
    r.delete_bucket(&bucket).await;
    r.sql(&format!("DROP TABLE public.{table}")).await;

    assert_ne!(drifted, original);
    assert_eq!(steps, Ok(()));
    assert_eq!(restored, original, "database rows are the captured ones");
    assert_eq!(keep.as_deref(), Some(&b"keep-original"[..]));
    assert_eq!(
        later.as_deref(),
        Some(&b"later"[..]),
        "a deleted object is back"
    );
    assert_eq!(extra, None, "an object the package does not have is gone");
    assert!(
        !r.work_root.join(work.id.simple().to_string()).exists(),
        "the work directory is wiped"
    );
}

#[tokio::test]
#[ignore = "needs a local Supabase stack, see module docs"]
async fn ac18_a_failing_database_step_changes_nothing() {
    let Some(s) = stack() else { return };
    let _stack = STACK_LOCK.lock().await;
    let r = rig(s).await;
    let (a, b) = (
        format!("it_fa_{}", Uuid::new_v4().simple()),
        format!("it_fb_{}", Uuid::new_v4().simple()),
    );
    for table in [&a, &b] {
        r.sql(&format!(
            "CREATE TABLE public.{table}(id int primary key, body text); \
             INSERT INTO public.{table} VALUES (1,'one')"
        ))
        .await;
    }
    let package = r.capture(1).await;

    // One table of the package is gone from the target, so the replacement cannot complete.
    r.sql(&format!(
        "DROP TABLE public.{a}; UPDATE public.{b} SET body = 'kept'"
    ))
    .await;
    let key = StorageKey::from_allocation_id(r.ids[1]);
    let work = r.work();
    let opened = r.restore.open(&work, &key, &package.sha256).await;
    let applied = r.restore.apply_db(&work).await;
    r.restore.close(&work).await;

    let after = r.rows(&b).await;
    r.sql(&format!("DROP TABLE public.{b}")).await;

    assert_eq!(opened, Ok(()));
    assert!(applied.is_err(), "the apply fails");
    assert_eq!(
        after,
        vec![(1, "kept".to_owned())],
        "the other table was neither truncated nor refilled"
    );
}

/// R8 / AC8.1: a token revoked after the backup point, a token never revoked and an unused
/// code are all refused after the restore. Needs `app_schemas` to include `public`.
#[tokio::test]
#[ignore = "needs a local Supabase stack, see module docs"]
async fn restore_invalidates_oauth_codes_and_tokens() {
    use domain_auth::{oauth::migrations as oauth_migrations, testing as store};
    use domain_auth::oauth_secrets::{generate_secret, OAuthSecretKey};
    const RESOURCE: &str = "https://cms.example/mcp";

    let Some(s) = stack() else { return };
    let _stack = STACK_LOCK.lock().await;
    let r = rig(s).await;
    oauth_migrations::run(&r.db).await.expect("oauth migrations");
    let key = OAuthSecretKey::new(b"oauth-secret-key-32-bytes-minimum!", b"legacy", b"gotrue")
        .unwrap();
    let grant = store::TokenGrant {
        client_id: "it-client",
        sub: "it-user",
        resource: RESOURCE,
        scope: "mcp:read",
    };
    let (a, b, code) = (
        generate_secret().unwrap(),
        generate_secret().unwrap(),
        generate_secret().unwrap(),
    );
    store::insert_access(&r.db, &key, &a, &grant).await.unwrap();
    store::insert_access(&r.db, &key, &b, &grant).await.unwrap();
    let new_code = store::NewCode {
        code: &code,
        client_id: "it-client",
        redirect_uri: "http://127.0.0.1/cb",
        resource: RESOURCE,
        scope: "mcp:read",
        sub: "it-user",
        code_challenge: "challenge",
    };
    store::insert_code(&r.db, &key, &new_code).await.unwrap();
    let package = r.capture(0).await;

    // Revoked after the backup point: the package still holds A as live.
    assert!(store::revoke_presented(&r.db, &key, &a).await.unwrap());

    let key0 = StorageKey::from_allocation_id(r.ids[0]);
    let work = r.work();
    let steps = async {
        r.restore
            .open(&work, &key0, &package.sha256)
            .await
            .map_err(|_| "open")?;
        r.restore.apply_db(&work).await.map_err(|_| "apply_db")
    }
    .await;
    r.restore.close(&work).await;

    let a_after = store::verify_access_token(&r.db, &key, &a, RESOURCE).await.unwrap();
    let b_after = store::verify_access_token(&r.db, &key, &b, RESOURCE).await.unwrap();
    let code_after = store::consume_code(&r.db, &key, &code).await.unwrap();
    let presence = r
        .db
        .query_one(Statement::from_string(
            DatabaseBackend::Postgres,
            "SELECT to_regclass('public.oauth_access_tokens') IS NOT NULL AS present".to_string(),
        ))
        .await
        .unwrap()
        .unwrap();
    let present: bool = presence.try_get("", "present").unwrap();

    assert_eq!(steps, Ok(()));
    assert!(present, "OAuth tables exist after the restore");
    assert!(a_after.is_none(), "a token revoked after the backup stays refused");
    assert!(b_after.is_none(), "a token never revoked is refused after the restore");
    assert!(code_after.is_none(), "an unused code from before the backup is refused");
}

/// Capture the stack into the staging directory of `rig`, as the backup worker does, and return
/// the id of its succeeded job with the stored SHA-256.
async fn captured_job(rig: &UploadRig, s: &Stack) -> (Uuid, String) {
    let created_at = chrono::Utc::now();
    let expires_at = created_at + chrono::Duration::hours(24);
    let allocation = rig
        .allocs
        .register(None, 64 << 20, 1, expires_at)
        .await
        .unwrap();
    let capture = PgStorageCaptureAdapter::new(
        registry_as(s, TARGET),
        rig.files.keys.clone(),
        rig.files.storage.clone(),
        reqwest::Client::new(),
        Arc::new(SystemClock),
        1000,
    );
    let outcome = capture
        .capture(&CaptureContext {
            job_id: Uuid::new_v4(),
            instance_id: TARGET.into(),
            correlation_id: "corr".into(),
            storage_key: allocation.storage_key.clone(),
        })
        .await
        .expect("capture");
    let package = outcome.package.expect("package");
    rig.allocs
        .mark_written(allocation.id, allocation.state_version)
        .await
        .unwrap();
    let id = Uuid::new_v4();
    let row = NewPackage {
        id,
        kind: PackageKind::Created,
        instance_id: TARGET.into(),
        actor_sub: "it-actor".into(),
        job_id: None,
        allocation_id: allocation.id,
        sha256: package.sha256.clone(),
        bytes: package.bytes as i64,
        manifest: package.manifest,
        created_at,
        expires_at,
    };
    rig.packages.insert(row).await.unwrap();
    (rig.seed_backup_job(id), package.sha256)
}

/// AC11: captured, downloaded and uploaded in parts, it is the same file and passes preflight.
#[tokio::test]
#[ignore = "needs a local Supabase stack, see module docs"]
async fn ac11_a_downloaded_package_uploads_in_parts_and_passes_preflight() {
    use axum::body::to_bytes;
    use axum::http::StatusCode;
    use sha2::{Digest, Sha256};

    let Some(s) = stack() else { return };
    let _stack = STACK_LOCK.lock().await;
    let mut rig = UploadRig::memory("real-upload").await;
    let work = TempDir::new("real-upload-work");
    rig.use_restore(Arc::new(SupabaseRestoreAdapter::new(
        registry_as(&s, TARGET),
        rig.files.keys.clone(),
        rig.files.storage.clone(),
        reqwest::Client::new(),
        work.root().join("w"),
        Limits::for_budget(64 << 20, 1000),
    )));

    // Random rows do not compress, so the package needs more than one part.
    let table = format!("it_up_{}", Uuid::new_v4().simple());
    let db = Database::connect(&s.db_url).await.unwrap();
    db.execute_unprepared(&format!(
        "CREATE TABLE public.{table} AS SELECT n AS id, gen_random_uuid() AS a, \
         gen_random_uuid() AS b FROM generate_series(1, 300000) AS n"
    ))
    .await
    .unwrap();

    let (job, stored) = captured_job(&rig, &s).await;
    let download = send(&rig.app, get(&format!("/backup/jobs/{job}/download"))).await;
    let downloaded_status = download.status();
    let file = to_bytes(download.into_body(), 64 << 20).await.unwrap();
    let id = rig.send_all(&file).await;
    let (status, body) = rig.complete(&id).await;
    rig.assert_preflight_passes(&body["package"]).await;
    db.execute_unprepared(&format!("DROP TABLE public.{table}"))
        .await
        .unwrap();

    assert_eq!(downloaded_status, StatusCode::OK);
    assert!(file.len() > 8 << 20, "more than one part: {}", file.len());
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(hex::encode(Sha256::digest(&file)), stored, "downloaded");
    assert_eq!(body["package"]["sha256"], stored, "uploaded");
}
