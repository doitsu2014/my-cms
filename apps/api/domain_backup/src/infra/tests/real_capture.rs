//! AC7, AC8, AC10 against a real Supabase stack (PostgreSQL 15 + Storage API): the capture
//! adapter produces an encrypted package that verifies, holds the data and leaks no plaintext.
//!
//! Opt-in (`-- --ignored`). Needs `BACKUP_IT_DB_URL`, `BACKUP_IT_STORAGE_URL` and
//! `BACKUP_IT_SERVICE_KEY`, and PostgreSQL 15 client tools first on `PATH`; each test returns
//! early with a message when the variables are unset.

use std::sync::Arc;

use sea_orm::{ConnectionTrait, Database};
use uuid::Uuid;

use super::fs_support::{ledger_row, FakeLedger, TempDir};
use crate::domain::clock::SystemClock;
use crate::domain::instance::{
    Environment, InstanceDef, InstanceRegistry, InstanceSecrets, Secret,
};
use crate::infra::fs_fixture_storage::FsFixtureStorage;
use crate::infra::supabase::pg_capture::PgStorageCaptureAdapter;
use crate::infra::supabase::{parse_jsonl, OBJECTS_ENTRY};
use crate::package::testkit::ring_of;
use crate::package::{open_package, Limits};
use crate::ports::allocation_store::AllocationState;
use crate::ports::capture::{CaptureAdapter, CaptureContext, CaptureError};
use crate::ports::fixture_storage::{FixtureStorage, StorageKey};
use crate::ports::job_store::ComponentOutcome;

pub(super) const MASTER_B64: &str = "BAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQ="; // 32 x 0x04
const CANARY: &str = "CANARY-IT-ROW-5d1e";

/// Tests share one stack and a restore replaces its whole content: they run one at a time.
pub(super) static STACK_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(super) struct Stack {
    pub db_url: String,
    pub storage_url: String,
    pub key: String,
}

pub(super) fn stack() -> Option<Stack> {
    let get = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    match (
        get("BACKUP_IT_DB_URL"),
        get("BACKUP_IT_STORAGE_URL"),
        get("BACKUP_IT_SERVICE_KEY"),
    ) {
        (Some(db_url), Some(storage_url), Some(key)) => Some(Stack {
            db_url,
            storage_url,
            key,
        }),
        _ => {
            eprintln!("skipped: BACKUP_IT_DB_URL, BACKUP_IT_STORAGE_URL, BACKUP_IT_SERVICE_KEY not all set");
            None
        }
    }
}

pub(super) fn registry(stack: &Stack) -> InstanceRegistry {
    registry_as(stack, "it")
}

/// The stack under the instance id `id`.
pub(super) fn registry_as(stack: &Stack, id: &str) -> InstanceRegistry {
    InstanceRegistry::from_defs(&[InstanceDef {
        id: id.into(),
        label: "Integration".into(),
        environment: Environment::Local,
        secrets: InstanceSecrets {
            db_url: Secret::new(stack.db_url.clone()),
            storage_url: Secret::new(stack.storage_url.clone()),
            service_role_key: Secret::new(stack.key.clone()),
            app_schemas: vec!["public".into()],
        },
    }])
}

pub(super) async fn put_object(
    http: &reqwest::Client,
    s: &Stack,
    bucket: &str,
    name: &str,
    body: &[u8],
) {
    let r = http
        .post(format!("{}/object/{bucket}/{name}", s.storage_url))
        .bearer_auth(&s.key)
        .header("x-upsert", "true")
        .header("content-type", "application/octet-stream")
        .body(body.to_vec())
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "upload {name}: {}", r.status());
}

#[tokio::test]
#[ignore = "needs a local Supabase stack, see module docs"]
async fn capture_writes_a_verifying_encrypted_package_and_flags_a_changed_object() {
    let Some(s) = stack() else { return };
    let _stack = STACK_LOCK.lock().await;
    let table = format!("it_capture_{}", Uuid::new_v4().simple());
    let bucket = format!("it-cap-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let http = reqwest::Client::new();
    let db = Database::connect(&s.db_url).await.unwrap();
    db.execute_unprepared(&format!(
        "CREATE TABLE public.{table}(id int primary key, body text); \
         INSERT INTO public.{table} VALUES (1,'{CANARY}'),(2,'two'),(3,'three')"
    ))
    .await
    .unwrap();
    let r = http
        .post(format!("{}/bucket", s.storage_url))
        .bearer_auth(&s.key)
        .json(&serde_json::json!({"id": bucket, "name": bucket, "public": false}))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "bucket: {}", r.status());
    let blob = vec![0xAB_u8; 3000];
    put_object(&http, &s, &bucket, "dir/with space.bin", &blob).await;
    put_object(&http, &s, &bucket, "changed.bin", b"original").await;
    // The listing says 999 bytes; the object has 8: it must be flagged, not captured.
    db.execute_unprepared(&format!(
        "UPDATE storage.objects SET metadata = jsonb_set(metadata, '{{size}}', '999') \
         WHERE bucket_id = '{bucket}' AND name = 'changed.bin'"
    ))
    .await
    .unwrap();

    let tmp = TempDir::new("real-capture");
    let id = Uuid::new_v4();
    let key = StorageKey::from_allocation_id(id);
    let storage: Arc<dyn FixtureStorage> = Arc::new(
        FsFixtureStorage::open(
            &tmp.root(),
            FakeLedger::with(vec![ledger_row(id, AllocationState::Registered, 64 << 20)]),
        )
        .unwrap(),
    );
    let keys = ring_of("it-key", MASTER_B64);
    let adapter = PgStorageCaptureAdapter::new(
        registry(&s),
        keys.clone(),
        storage.clone(),
        reqwest::Client::new(),
        Arc::new(SystemClock),
        1000,
    );
    let outcome = adapter
        .capture(&CaptureContext {
            job_id: Uuid::new_v4(),
            instance_id: "it".into(),
            correlation_id: "corr".into(),
            storage_key: key.clone(),
        })
        .await;

    // Clean up before asserting so a failure leaves nothing behind.
    db.execute_unprepared(&format!("DROP TABLE public.{table}"))
        .await
        .unwrap();
    for name in ["dir/with%20space.bin", "changed.bin"] {
        http.delete(format!("{}/object/{bucket}/{name}", s.storage_url))
            .bearer_auth(&s.key)
            .send()
            .await
            .unwrap();
    }
    http.delete(format!("{}/bucket/{bucket}", s.storage_url))
        .bearer_auth(&s.key)
        .send()
        .await
        .unwrap();

    let outcome = outcome.expect("capture");
    let package = outcome.package.expect("package");
    let states: Vec<_> = outcome.components.0.iter().map(|c| c.state).collect();
    assert_eq!(
        states,
        [
            ComponentOutcome::Captured,
            ComponentOutcome::Captured,
            ComponentOutcome::Flagged
        ]
    );
    assert_eq!(outcome.components.warnings(), 1);

    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut storage.open_file(&key).await.unwrap(), &mut raw).unwrap();
    assert_eq!(raw.len() as u64, package.bytes);
    // AC10: nothing readable inside the package, and no connection secret anywhere.
    for needle in [CANARY, "service_role", s.key.as_str()] {
        assert!(
            !raw.windows(needle.len()).any(|w| w == needle.as_bytes()),
            "leak: {needle}"
        );
    }
    let mut opened = open_package(
        storage.open_file(&key).await.unwrap(),
        keys.opening_keys(),
        &Limits::for_budget(64 << 20, 1000),
    )
    .unwrap();
    opened.verify_all().unwrap();
    let manifest = opened.manifest().clone();
    assert_eq!(manifest.source.instance_id, "it");
    assert_eq!(manifest.versions.pg_major, 15);
    assert_eq!(
        manifest.counts.tables.get(&format!("public.{table}")),
        Some(&3)
    );
    assert_eq!(manifest.flagged_objects.len(), 1);
    assert_eq!(manifest.flagged_objects[0].name, "changed.bin");
    assert_eq!(manifest.flagged_objects[0].reason, "SIZE_CHANGED");
    let entry = |name: &str| {
        manifest
            .components
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .clone()
    };
    let dump = opened.read_component(&entry("database")).unwrap();
    assert!(dump.starts_with(b"PGDMP"));
    // The custom format compresses; pg_restore turns it back into readable SQL.
    let sql = crate::infra::supabase::run_tool(
        "pg_restore",
        &["--data-only".into(), "-f".into(), "-".into()],
        &[],
        &dump,
        1 << 20,
    )
    .await
    .expect("pg_restore reads the dump");
    assert!(
        sql.windows(CANARY.len()).any(|w| w == CANARY.as_bytes()),
        "the sealed dump holds the row"
    );
    // AC7: the manifest states the limit, and the listing is real JSON Lines.
    assert!(manifest.consistency.contains("not point-in-time"));
    assert_eq!(entry("storage_objects").entry, "storage/objects.jsonl.enc");
    assert_eq!(entry("storage_objects").entry, OBJECTS_ENTRY);
    let listing = parse_jsonl(&opened.read_component(&entry("storage_objects")).unwrap())
        .expect("the listing is JSON Lines");
    let kept = listing
        .iter()
        .find(|o| o.name == "dir/with space.bin")
        .expect("kept object");
    let blob_entry = manifest
        .components
        .iter()
        .find(|c| Some(&c.entry) == kept.blob.as_ref())
        .expect("blob entry");
    assert_eq!(opened.read_component(blob_entry).unwrap(), blob);
    assert!(listing
        .iter()
        .any(|o| o.name == "changed.bin" && o.blob.is_none()));
    assert_eq!(manifest.counts.storage_objects, 2);

    // AC7 tail: the offline decrypt writes the listing as `storage/objects.jsonl`.
    let zip = tmp.root().join("package.zip");
    std::fs::write(&zip, &raw).unwrap();
    let out = tmp.root().join("decrypted");
    crate::package::decrypt_to_dir(
        &zip,
        &out,
        keys.opening_keys(),
        &Limits::for_budget(64 << 20, 1000),
    )
    .expect("decrypt");
    let jsonl = std::fs::read(out.join("storage/objects.jsonl")).unwrap();
    assert_eq!(parse_jsonl(&jsonl).unwrap().len(), 2);
}

/// Pins the Storage API v1.60.2 behaviour the AC9 fix depends on: a deleted object is answered
/// with HTTP 400 and a body that says 404. Fails loudly if a Storage upgrade changes it.
#[tokio::test]
#[ignore = "needs a local Supabase stack, see module docs"]
async fn storage_answers_a_deleted_object_with_400_and_a_404_body() {
    let Some(s) = stack() else { return };
    let _stack = STACK_LOCK.lock().await;
    let http = reqwest::Client::new();
    let bucket = format!("it-gone-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let r = http
        .post(format!("{}/bucket", s.storage_url))
        .bearer_auth(&s.key)
        .json(&serde_json::json!({"id": bucket, "name": bucket, "public": false}))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "bucket: {}", r.status());
    put_object(&http, &s, &bucket, "gone.bin", b"x").await;
    let object_url = format!("{}/object/{bucket}/gone.bin", s.storage_url);
    let r = http
        .delete(&object_url)
        .bearer_auth(&s.key)
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "delete: {}", r.status());
    let r = http
        .get(format!(
            "{}/object/authenticated/{bucket}/gone.bin",
            s.storage_url
        ))
        .bearer_auth(&s.key)
        .send()
        .await
        .unwrap();
    let status = r.status().as_u16();
    let body: serde_json::Value = r.json().await.unwrap();
    http.delete(format!("{}/bucket/{bucket}", s.storage_url))
        .bearer_auth(&s.key)
        .send()
        .await
        .unwrap();
    assert_eq!(status, 400);
    assert_eq!(body["statusCode"], "404");
}

/// A Storage API front that deletes `deleted.bin` through the real API the moment a capture
/// asks for it, then forwards the request: the object is listed at the snapshot and gone when
/// read, exactly the AC9 race, with the real Storage answering.
async fn deleting_proxy(real: String, key: String, bucket: String) -> String {
    use axum::body::Body;
    use axum::extract::{Request, State};
    use axum::response::Response;
    #[derive(Clone)]
    struct Real(String, String, String);
    async fn forward(State(Real(real, key, bucket)): State<Real>, req: Request) -> Response {
        let http = reqwest::Client::new();
        let path = req.uri().path().to_owned();
        if path.ends_with("/deleted.bin") {
            http.delete(format!("{real}/object/{bucket}/deleted.bin"))
                .bearer_auth(&key)
                .send()
                .await
                .unwrap();
        }
        let upstream = http
            .get(format!("{real}{path}"))
            .bearer_auth(&key)
            .send()
            .await
            .unwrap();
        let mut out = Response::builder().status(upstream.status().as_u16());
        for name in ["content-type", "etag"] {
            if let Some(v) = upstream.headers().get(name) {
                out = out.header(name, v);
            }
        }
        out.body(Body::from(upstream.bytes().await.unwrap()))
            .unwrap()
    }
    let app = axum::Router::new()
        .fallback(forward)
        .with_state(Real(real, key, bucket));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

/// AC9 end to end: an object listed at the snapshot and deleted before its bytes are read is
/// flagged `deleted_during_capture`; the backup still succeeds, with a warning.
#[tokio::test]
#[ignore = "needs a local Supabase stack, see module docs"]
async fn capture_flags_an_object_deleted_after_the_snapshot_and_still_succeeds() {
    let Some(s) = stack() else { return };
    let _stack = STACK_LOCK.lock().await;
    let http = reqwest::Client::new();
    let bucket = format!("it-del-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let r = http
        .post(format!("{}/bucket", s.storage_url))
        .bearer_auth(&s.key)
        .json(&serde_json::json!({"id": bucket, "name": bucket, "public": false}))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "bucket: {}", r.status());
    put_object(&http, &s, &bucket, "kept.bin", b"kept").await;
    put_object(&http, &s, &bucket, "deleted.bin", b"doomed").await;

    let front = deleting_proxy(s.storage_url.clone(), s.key.clone(), bucket.clone()).await;
    let good = registry(&s);
    let through_proxy = InstanceRegistry::from_defs(&[InstanceDef {
        id: "it".into(),
        label: "Integration".into(),
        environment: Environment::Local,
        secrets: InstanceSecrets {
            storage_url: Secret::new(front),
            ..good.secrets("it").unwrap().clone()
        },
    }]);
    let tmp = TempDir::new("real-capture-deleted");
    let id = Uuid::new_v4();
    let key = StorageKey::from_allocation_id(id);
    let storage: Arc<dyn FixtureStorage> = Arc::new(
        FsFixtureStorage::open(
            &tmp.root(),
            FakeLedger::with(vec![ledger_row(id, AllocationState::Registered, 64 << 20)]),
        )
        .unwrap(),
    );
    let adapter = PgStorageCaptureAdapter::new(
        through_proxy,
        ring_of("it-key", MASTER_B64),
        storage.clone(),
        reqwest::Client::new(),
        Arc::new(SystemClock),
        1000,
    );
    let outcome = adapter
        .capture(&CaptureContext {
            job_id: Uuid::new_v4(),
            instance_id: "it".into(),
            correlation_id: "corr".into(),
            storage_key: key.clone(),
        })
        .await;

    http.delete(format!("{}/object/{bucket}/kept.bin", s.storage_url))
        .bearer_auth(&s.key)
        .send()
        .await
        .unwrap();
    http.delete(format!("{}/bucket/{bucket}", s.storage_url))
        .bearer_auth(&s.key)
        .send()
        .await
        .unwrap();

    let outcome = outcome.expect("a deleted object does not fail the capture");
    assert_eq!(outcome.components.warnings(), 1);
    let manifest = outcome.package.expect("package").manifest;
    let flagged: Vec<_> = manifest["flagged_objects"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["bucket"] == bucket.as_str())
        .collect();
    assert_eq!(flagged.len(), 1);
    assert_eq!(flagged[0]["name"], "deleted.bin");
    assert_eq!(flagged[0]["reason"], "deleted_during_capture");
}

/// AC8: Storage unreachable (database fine) ends the capture `StorageUnavailable`.
#[tokio::test]
#[ignore = "needs a local Supabase stack, see module docs"]
async fn capture_reports_a_storage_outage_and_leaves_no_partial_file() {
    let Some(s) = stack() else { return };
    let _stack = STACK_LOCK.lock().await;
    let tmp = TempDir::new("real-capture-outage");
    let id = Uuid::new_v4();
    let key = StorageKey::from_allocation_id(id);
    let storage: Arc<dyn FixtureStorage> = Arc::new(
        FsFixtureStorage::open(
            &tmp.root(),
            FakeLedger::with(vec![ledger_row(id, AllocationState::Registered, 8 << 20)]),
        )
        .unwrap(),
    );
    let good = registry(&s);
    let down = InstanceRegistry::from_defs(&[InstanceDef {
        id: "it".into(),
        label: "Integration".into(),
        environment: Environment::Local,
        secrets: InstanceSecrets {
            storage_url: Secret::new("http://127.0.0.1:1"),
            ..good.secrets("it").unwrap().clone()
        },
    }]);
    let adapter = PgStorageCaptureAdapter::new(
        down,
        ring_of("it-key", MASTER_B64),
        storage.clone(),
        reqwest::Client::new(),
        Arc::new(SystemClock),
        1000,
    );
    let result = adapter
        .capture(&CaptureContext {
            job_id: Uuid::new_v4(),
            instance_id: "it".into(),
            correlation_id: "corr".into(),
            storage_key: key.clone(),
        })
        .await;
    assert_eq!(result.err(), Some(CaptureError::StorageUnavailable));
    assert!(
        storage.open_file(&key).await.is_err(),
        "the partial file is removed"
    );
}

#[tokio::test]
#[ignore = "needs a local Supabase stack, see module docs"]
async fn capture_fails_without_leaving_a_partial_file_when_the_database_is_unreachable() {
    let Some(s) = stack() else { return };
    let _stack = STACK_LOCK.lock().await;
    let tmp = TempDir::new("real-capture-fail");
    let id = Uuid::new_v4();
    let key = StorageKey::from_allocation_id(id);
    let storage: Arc<dyn FixtureStorage> = Arc::new(
        FsFixtureStorage::open(
            &tmp.root(),
            FakeLedger::with(vec![ledger_row(id, AllocationState::Registered, 8 << 20)]),
        )
        .unwrap(),
    );
    let mut bad = registry(&s);
    bad = InstanceRegistry::from_defs(&[InstanceDef {
        id: "it".into(),
        label: "Integration".into(),
        environment: Environment::Local,
        secrets: InstanceSecrets {
            db_url: Secret::new("postgres://nobody:nopass@127.0.0.1:1/none"),
            ..bad.secrets("it").unwrap().clone()
        },
    }]);
    let adapter = PgStorageCaptureAdapter::new(
        bad,
        ring_of("it-key", MASTER_B64),
        storage.clone(),
        reqwest::Client::new(),
        Arc::new(SystemClock),
        1000,
    );
    let result = adapter
        .capture(&CaptureContext {
            job_id: Uuid::new_v4(),
            instance_id: "it".into(),
            correlation_id: "corr".into(),
            storage_key: key.clone(),
        })
        .await;
    assert!(result.is_err());
    assert!(
        storage.open_file(&key).await.is_err(),
        "the partial file is removed"
    );
}
