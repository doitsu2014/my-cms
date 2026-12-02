//! Handler tests for download, upload, preflight and restore (AC13, AC14, AC15 verdict path,
//! AC16, AC24, AC28). In-memory stores, a real staging directory and a scripted restore adapter;
//! no Docker. Acceptance of a restore job (202, replay, `INSTANCE_BUSY`) needs a database and is
//! covered by the ignored tests in `infra/tests/package_http.rs`.

use std::io::{Cursor, Write};
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{header, StatusCode};
use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::http::Files;
use super::test_support::*;
use crate::infra::fs_fixture_storage::FsFixtureStorage;
use crate::lifecycle::test_support::{MemAllocStore, MemPackageStore, ScriptedRestore};
use crate::package::crypto::MasterKey;
use crate::package::{inspect, testkit, PackageWriter};
use crate::ports::allocation_store::{AllocationState, AllocationStore};
use crate::ports::audit::AuditEventKind;
use crate::ports::fixture_storage::FixtureStorage;
use crate::ports::job_store::JobStore;
use crate::ports::package_store::{
    NewPackage, PackageKind, PackageRow, PackageStore, PreflightStatus, PreflightVerdict,
};

const TARGET: &str = "local-1";

struct H {
    ready: ReadyApp,
    app: axum::Router,
    allocs: Arc<MemAllocStore>,
    storage: Arc<FsFixtureStorage>,
    packages: Arc<MemPackageStore>,
    restore: Arc<ScriptedRestore>,
    audit: Arc<SpyAudit>,
}

async fn harness_with(tag: &str, audit: Arc<SpyAudit>, instances: &[(&str, &str)]) -> H {
    let ready = ready_offline_with(tag, audit.clone(), instances).await;
    let allocs = MemAllocStore::new(ready.log.clone());
    let storage = Arc::new(FsFixtureStorage::open(&ready.root, allocs.clone()).unwrap());
    let packages = MemPackageStore::new();
    let restore = ScriptedRestore::new(vec![]);
    let files = Files {
        storage: storage.clone(),
        allocs: allocs.clone(),
        packages: packages.clone(),
        restore: restore.clone(),
        master: testkit::master(),
    };
    let app = app_from_state(ready.state.clone().with_files(files));
    H {
        ready,
        app,
        allocs,
        storage,
        packages,
        restore,
        audit,
    }
}

async fn harness(tag: &str) -> H {
    harness_with(tag, SpyAudit::recording(), &[(TARGET, "local")]).await
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn hours(n: i64) -> DateTime<Utc> {
    Utc::now() + Duration::hours(n)
}

/// A package file in staging plus its index row.
async fn seed(h: &H, bytes: &[u8], kind: PackageKind, expires: DateTime<Utc>) -> PackageRow {
    let alloc = h.allocs.register(None, 1 << 20, 1, expires).await.unwrap();
    let mut new = h.storage.create_file(&alloc.storage_key).await.unwrap();
    new.file.write_all(bytes).unwrap();
    drop(new);
    h.allocs
        .mark_written_sized(alloc.id, alloc.state_version, bytes.len() as u64)
        .await
        .unwrap();
    let manifest = serde_json::to_value(
        inspect(Cursor::new(bytes.to_vec()), &testkit::limits())
            .map(|i| i.manifest)
            .unwrap(),
    )
    .unwrap();
    let id = Uuid::new_v4();
    h.packages
        .insert(NewPackage {
            id,
            kind,
            instance_id: TARGET.to_owned(),
            actor_sub: "test-admin".to_owned(),
            job_id: None,
            allocation_id: alloc.id,
            sha256: sha(bytes),
            bytes: bytes.len() as i64,
            manifest,
            created_at: Utc::now(),
            expires_at: expires,
        })
        .await
        .unwrap();
    h.packages.get(id).await.unwrap().unwrap()
}

fn kinds(h: &H) -> Vec<AuditEventKind> {
    h.audit.events().iter().map(|e| e.event).collect()
}

fn upload_request(uri: &str, content_type: &str, body: Vec<u8>) -> axum::http::Request<Body> {
    builder("POST", uri)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap()
}

// ---------------------------------------------------------------- download (AC13, AC24)

#[tokio::test]
async fn download_streams_the_verified_zip_and_audits_the_grant() {
    let h = harness("dl-ok").await;
    let bytes = testkit::sample_package();
    let package = seed(&h, &bytes, PackageKind::Created, hours(24)).await;
    let job = h
        .ready
        .store
        .seed_succeeded_backup(TARGET, Some(package.id));

    let response = send(&h.app, get(&format!("/backup/jobs/{job}/download"))).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/zip");
    assert_eq!(
        response.headers()[header::CONTENT_DISPOSITION],
        format!("attachment; filename=\"backup-{TARGET}-{job}.zip\"").as_str()
    );
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    assert_eq!(body.as_ref(), bytes.as_slice());
    let events = h.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event, AuditEventKind::DownloadGranted);
    assert_eq!(events[0].package_id, Some(package.id));
    assert_eq!(events[0].job_id, Some(job));
}

#[tokio::test]
async fn download_denials_return_no_bytes_and_leave_a_denial_audit_row() {
    let h = harness("dl-deny").await;
    let bytes = testkit::sample_package();

    // A modified file (AC13): the stored hash no longer matches.
    let tampered = seed(&h, &bytes, PackageKind::Created, hours(24)).await;
    let path = h
        .ready
        .root
        .join("alloc")
        .join(format!("{}.bin", tampered.allocation_id));
    let mut changed = bytes.clone();
    changed[40] ^= 0xFF;
    std::fs::write(&path, &changed).unwrap();
    let job = h
        .ready
        .store
        .seed_succeeded_backup(TARGET, Some(tampered.id));
    let json = json_of(send(&h.app, get(&format!("/backup/jobs/{job}/download"))).await).await;
    assert_error(
        &json,
        StatusCode::FORBIDDEN,
        "Forbidden",
        "CHECKSUM_MISMATCH",
        "tampered",
    );

    // An expired package.
    let expired = seed(&h, &bytes, PackageKind::Created, hours(-1)).await;
    let job = h
        .ready
        .store
        .seed_succeeded_backup(TARGET, Some(expired.id));
    let json = json_of(send(&h.app, get(&format!("/backup/jobs/{job}/download"))).await).await;
    assert_error(
        &json,
        StatusCode::FORBIDDEN,
        "Forbidden",
        "PACKAGE_EXPIRED",
        "expired",
    );

    // A job that is not a succeeded backup with a package.
    let queued = h.ready.store.seed_operation(TARGET, "backup", None);
    let json = json_of(send(&h.app, get(&format!("/backup/jobs/{queued}/download"))).await).await;
    assert_error(
        &json,
        StatusCode::FORBIDDEN,
        "Forbidden",
        "DOWNLOAD_DENIED",
        "queued",
    );
    let no_package = h.ready.store.seed_succeeded_backup(TARGET, None);
    let json =
        json_of(send(&h.app, get(&format!("/backup/jobs/{no_package}/download"))).await).await;
    assert_error(
        &json,
        StatusCode::FORBIDDEN,
        "Forbidden",
        "DOWNLOAD_DENIED",
        "no package",
    );

    assert_eq!(
        kinds(&h),
        vec![AuditEventKind::DownloadDenied; 4],
        "every denial is audited and nothing was granted"
    );
}

#[tokio::test]
async fn download_of_an_unknown_malformed_or_foreign_job_is_the_same_404() {
    let h = harness("dl-404").await;
    let foreign = h.ready.store.seed_succeeded_backup("not-allowlisted", None);
    for id in [
        Uuid::new_v4().to_string(),
        "not-a-uuid".to_owned(),
        foreign.to_string(),
    ] {
        let json = json_of(send(&h.app, get(&format!("/backup/jobs/{id}/download"))).await).await;
        assert_error(
            &json,
            StatusCode::NOT_FOUND,
            "NotFound",
            "JOB_NOT_FOUND",
            &id,
        );
    }
    assert!(h.audit.events().is_empty());
}

#[tokio::test]
async fn download_fails_closed_when_the_grant_cannot_be_audited() {
    let h = harness_with("dl-audit", SpyAudit::failing(), &[(TARGET, "local")]).await;
    let package = seed(
        &h,
        &testkit::sample_package(),
        PackageKind::Created,
        hours(24),
    )
    .await;
    let job = h
        .ready
        .store
        .seed_succeeded_backup(TARGET, Some(package.id));
    let response = send(&h.app, get(&format!("/backup/jobs/{job}/download"))).await;
    let json = json_of(response).await;
    assert_error(
        &json,
        StatusCode::SERVICE_UNAVAILABLE,
        "Unavailable",
        "AUDIT_UNAVAILABLE",
        "audit down",
    );
}

// ---------------------------------------------------------------- upload (AC14, AC24)

#[tokio::test]
async fn upload_stores_a_structurally_valid_package_for_24_hours() {
    let h = harness("up-ok").await;
    let bytes = testkit::sample_package();
    let json = json_of(
        send(
            &h.app,
            upload_request(
                "/backup/packages?target=local-1",
                "application/zip",
                bytes.clone(),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(json.0, StatusCode::CREATED, "{}", json.1);
    let package = &json.1["package"];
    assert_eq!(package["target_instance_id"], TARGET);
    assert_eq!(package["source"]["instance_id"], "inst-1");
    assert_eq!(package["bytes"], bytes.len());
    assert_eq!(package["sha256"], sha(&bytes));

    let rows = h.packages.all();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, PackageKind::Uploaded);
    assert_eq!(rows[0].preflight, None);
    let allocation = h.allocs.get(rows[0].allocation_id).await.unwrap().unwrap();
    assert_eq!(allocation.state, AllocationState::Written);
    assert!(allocation.expires_at <= hours(24) && allocation.expires_at > hours(23));
    assert_eq!(kinds(&h), vec![AuditEventKind::PackageUploaded]);
    assert_eq!(
        h.audit.events()[0].source_instance_id.as_deref(),
        Some("inst-1")
    );
}

#[tokio::test]
async fn upload_rejects_unsafe_packages_with_a_reason_and_releases_the_allocation() {
    let h = harness("up-reject").await;
    let cases: Vec<(&str, Vec<u8>, &str)> = vec![
        ("not a zip", b"definitely not a zip".to_vec(), "ZIP_CORRUPT"),
        (
            "no manifest",
            testkit::raw_zip(&[("a.txt", b"x", None)]),
            "MANIFEST_MISSING",
        ),
        (
            "traversal",
            testkit::raw_zip(&[("../x", b"x", None)]),
            "UNSAFE_PATH",
        ),
    ];
    for (name, body, reason) in cases {
        let json = json_of(
            send(
                &h.app,
                upload_request("/backup/packages?target=local-1", "application/zip", body),
            )
            .await,
        )
        .await;
        assert_error(
            &json,
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unprocessable",
            reason,
            name,
        );
    }
    assert!(
        h.packages.all().is_empty(),
        "a rejected upload leaves no package row"
    );
    let released = h
        .allocs
        .all()
        .into_iter()
        .filter(|a| a.state == AllocationState::ReleasePending)
        .count();
    assert_eq!(released, 3);
    assert!(kinds(&h)
        .iter()
        .all(|k| *k == AuditEventKind::PreflightRejected));
}

#[tokio::test]
async fn upload_refuses_a_bad_media_type_target_or_declared_size_before_staging() {
    let h = harness("up-refuse").await;
    let zip = testkit::sample_package();
    let json = json_of(
        send(
            &h.app,
            upload_request(
                "/backup/packages?target=local-1",
                "application/json",
                zip.clone(),
            ),
        )
        .await,
    )
    .await;
    assert_error(
        &json,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "UnsupportedMediaType",
        "UNSUPPORTED_MEDIA_TYPE",
        "type",
    );
    let json = json_of(
        send(
            &h.app,
            upload_request(
                "/backup/packages?target=unknown-9",
                "application/zip",
                zip.clone(),
            ),
        )
        .await,
    )
    .await;
    assert_error(
        &json,
        StatusCode::BAD_REQUEST,
        "ValidationError",
        "INSTANCE_NOT_ALLOWED",
        "target",
    );
    let json = json_of(
        send(
            &h.app,
            upload_request("/backup/packages", "application/zip", zip.clone()),
        )
        .await,
    )
    .await;
    assert_error(
        &json,
        StatusCode::BAD_REQUEST,
        "ValidationError",
        "MALFORMED_REQUEST",
        "no target",
    );
    let oversized = builder("POST", "/backup/packages?target=local-1")
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_LENGTH, "999999999999")
        .body(Body::empty())
        .unwrap();
    let json = json_of(send(&h.app, oversized).await).await;
    assert_error(
        &json,
        StatusCode::PAYLOAD_TOO_LARGE,
        "PayloadTooLarge",
        "PAYLOAD_TOO_LARGE",
        "size",
    );
    assert!(h.allocs.all().is_empty(), "nothing was staged");
}

// ---------------------------------------------------------------- preflight (AC14, AC15, AC24)

fn preflight_request(package: &str, target: &str) -> axum::http::Request<Body> {
    post_json(
        "/backup/preflight",
        &format!(r#"{{"package_id":"{package}","target_instance_id":"{target}"}}"#),
    )
}

#[tokio::test]
async fn preflight_passes_a_sound_package_and_stores_the_verdict_for_the_target() {
    let h = harness("pf-ok").await;
    let package = seed(
        &h,
        &testkit::sample_package(),
        PackageKind::Uploaded,
        hours(24),
    )
    .await;
    let json =
        json_of(send(&h.app, preflight_request(&package.id.to_string(), TARGET)).await).await;
    assert_eq!(json.0, StatusCode::OK, "{}", json.1);
    assert_eq!(json.1["verdict"], "passed");
    assert_eq!(json.1["reason_code"], serde_json::Value::Null);
    let report = &json.1["report"];
    assert_eq!(report["source"]["instance_id"], "inst-1");
    assert_eq!(report["target"]["instance_id"], TARGET);
    assert_eq!(report["target"]["environment"], "local");
    assert_eq!(report["components"][0]["name"], "database");
    assert!(report["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w.as_str().unwrap().contains("re-enrol MFA")));
    let stored = h
        .packages
        .get(package.id)
        .await
        .unwrap()
        .unwrap()
        .preflight
        .unwrap();
    assert_eq!(
        (stored.status, stored.target.as_str()),
        (PreflightStatus::Passed, TARGET)
    );
    assert_eq!(kinds(&h), vec![AuditEventKind::PreflightPassed]);
}

/// AC30 (Postman): the collection preflights and restores the package its own backup created,
/// so a `created` package must pass preflight for a target exactly like an uploaded one.
#[tokio::test]
async fn preflight_passes_a_created_package_too() {
    let h = harness("pf-created").await;
    let package = seed(
        &h,
        &testkit::sample_package(),
        PackageKind::Created,
        hours(24 * 30),
    )
    .await;
    let json =
        json_of(send(&h.app, preflight_request(&package.id.to_string(), TARGET)).await).await;
    assert_eq!(json.0, StatusCode::OK, "{}", json.1);
    assert_eq!(json.1["verdict"], "passed");
    let stored = h.packages.get(package.id).await.unwrap().unwrap().preflight;
    assert_eq!(stored.unwrap().status, PreflightStatus::Passed);
}

#[tokio::test]
async fn preflight_rejects_a_tampered_file_without_reading_the_target() {
    let h = harness("pf-tamper").await;
    let package = seed(
        &h,
        &testkit::sample_package(),
        PackageKind::Uploaded,
        hours(24),
    )
    .await;
    let path = h
        .ready
        .root
        .join("alloc")
        .join(format!("{}.bin", package.allocation_id));
    let mut changed = std::fs::read(&path).unwrap();
    changed[40] ^= 0xFF;
    std::fs::write(&path, changed).unwrap();
    let json =
        json_of(send(&h.app, preflight_request(&package.id.to_string(), TARGET)).await).await;
    assert_eq!(json.1["verdict"], "rejected");
    assert_eq!(json.1["reason_code"], "CHECKSUM_MISMATCH");
    assert_eq!(json.1["report"], serde_json::Value::Null);
    assert!(
        h.restore.calls().is_empty(),
        "the target is not read for an unsound package"
    );
    assert_eq!(kinds(&h), vec![AuditEventKind::PreflightRejected]);
}

#[tokio::test]
async fn preflight_rejects_a_package_sealed_under_an_unknown_key_id() {
    let h = harness("pf-key").await;
    let other = MasterKey::from_base64("other-key", testkit::MASTER_B64).unwrap();
    let mut writer =
        PackageWriter::new(Cursor::new(Vec::new()), testkit::PACKAGE_ID, &other).unwrap();
    for (name, entry, data) in testkit::components() {
        writer.add_component(name, entry, &data).unwrap();
    }
    let bytes = writer.finish(testkit::meta()).unwrap().into_inner();
    let package = seed(&h, &bytes, PackageKind::Uploaded, hours(24)).await;
    let json =
        json_of(send(&h.app, preflight_request(&package.id.to_string(), TARGET)).await).await;
    assert_eq!(
        (&json.1["verdict"], &json.1["reason_code"]),
        (&"rejected".into(), &"UNKNOWN_KEY_ID".into())
    );
}

#[tokio::test]
async fn preflight_of_an_unknown_package_or_target_returns_no_data() {
    let h = harness("pf-404").await;
    let package = seed(
        &h,
        &testkit::sample_package(),
        PackageKind::Uploaded,
        hours(24),
    )
    .await;
    for id in [Uuid::new_v4().to_string(), "nope".to_owned()] {
        let json = json_of(send(&h.app, preflight_request(&id, TARGET)).await).await;
        assert_error(
            &json,
            StatusCode::NOT_FOUND,
            "NotFound",
            "PACKAGE_NOT_FOUND",
            &id,
        );
    }
    let json = json_of(
        send(
            &h.app,
            preflight_request(&package.id.to_string(), "unknown-9"),
        )
        .await,
    )
    .await;
    assert_error(
        &json,
        StatusCode::BAD_REQUEST,
        "ValidationError",
        "INSTANCE_NOT_ALLOWED",
        "target",
    );
    assert!(h.audit.events().is_empty());
}

// ---------------------------------------------------------------- restore (AC16, AC21 refusals, AC28)

fn restore_request(body: &str, key: Option<&str>) -> axum::http::Request<Body> {
    let mut b = builder("POST", "/backup/restore").header(header::CONTENT_TYPE, "application/json");
    if let Some(key) = key {
        b = b.header("Idempotency-Key", key);
    }
    b.body(Body::from(body.to_owned())).unwrap()
}

fn restore_body(package: Uuid, target: &str, confirm: Option<&str>) -> String {
    let confirm = confirm.map_or(String::new(), |c| format!(r#","confirm_target":"{c}""#));
    format!(r#"{{"package_id":"{package}","target_instance_id":"{target}"{confirm}}}"#)
}

async fn passed_for(h: &H, package: &PackageRow, target: &str) {
    h.packages
        .set_preflight(
            package.id,
            PreflightVerdict {
                status: PreflightStatus::Passed,
                target: target.to_owned(),
                reason_code: None,
                report: None,
            },
        )
        .await
        .unwrap();
}

async fn refusal(
    h: &H,
    request: axum::http::Request<Body>,
    status: StatusCode,
    code: &str,
    reason: &str,
) {
    let json = json_of(send(&h.app, request).await).await;
    assert_error(&json, status, code, reason, reason);
    assert!(
        !kinds(h).contains(&AuditEventKind::RestoreConfirmed),
        "{reason}: a refused restore is not confirmed"
    );
}

#[tokio::test]
async fn restore_refuses_every_missing_confirmation_before_any_job_exists() {
    let h = harness_with(
        "rs-refuse",
        SpyAudit::recording(),
        &[(TARGET, "local"), ("prod-1", "production")],
    )
    .await;
    let package = seed(
        &h,
        &testkit::sample_package(),
        PackageKind::Uploaded,
        hours(24),
    )
    .await;
    let key = Some("restore-key-0001");

    // No confirm_target, a wrong one (AC16).
    refusal(
        &h,
        restore_request(&restore_body(package.id, TARGET, None), key),
        StatusCode::BAD_REQUEST,
        "ValidationError",
        "CONFIRMATION_REQUIRED",
    )
    .await;
    refusal(
        &h,
        restore_request(&restore_body(package.id, TARGET, Some("other")), key),
        StatusCode::BAD_REQUEST,
        "ValidationError",
        "CONFIRMATION_REQUIRED",
    )
    .await;
    // No passed preflight yet, then a pass for another target.
    refusal(
        &h,
        restore_request(&restore_body(package.id, TARGET, Some(TARGET)), key),
        StatusCode::CONFLICT,
        "Conflict",
        "PREFLIGHT_REQUIRED",
    )
    .await;
    passed_for(&h, &package, "prod-1").await;
    refusal(
        &h,
        restore_request(&restore_body(package.id, TARGET, Some(TARGET)), key),
        StatusCode::CONFLICT,
        "Conflict",
        "PREFLIGHT_REQUIRED",
    )
    .await;
    // Production is disabled in code (AC28), even with a passed preflight.
    refusal(
        &h,
        restore_request(&restore_body(package.id, "prod-1", Some("prod-1")), key),
        StatusCode::FORBIDDEN,
        "Forbidden",
        "PRODUCTION_RESTORE_DISABLED",
    )
    .await;
    // Idempotency key, unknown fields and unknown package.
    passed_for(&h, &package, TARGET).await;
    refusal(
        &h,
        restore_request(&restore_body(package.id, TARGET, Some(TARGET)), None),
        StatusCode::BAD_REQUEST,
        "ValidationError",
        "IDEMPOTENCY_KEY_REQUIRED",
    )
    .await;
    refusal(
        &h,
        restore_request(&format!(r#"{{"package_id":"{}","target_instance_id":"{TARGET}","confirm_target":"{TARGET}","db_url":"x"}}"#, package.id), key),
        StatusCode::BAD_REQUEST,
        "ValidationError",
        "MALFORMED_REQUEST",
    )
    .await;
    refusal(
        &h,
        restore_request(&restore_body(Uuid::new_v4(), TARGET, Some(TARGET)), key),
        StatusCode::NOT_FOUND,
        "NotFound",
        "PACKAGE_NOT_FOUND",
    )
    .await;
    let jobs = h
        .ready
        .store
        .list(&[TARGET.to_owned()], 10, None)
        .await
        .unwrap();
    assert!(jobs.is_empty(), "no job was created");
}

#[tokio::test]
async fn restore_refuses_an_expired_package() {
    let h = harness("rs-expired").await;
    let package = seed(
        &h,
        &testkit::sample_package(),
        PackageKind::Uploaded,
        hours(-1),
    )
    .await;
    passed_for(&h, &package, TARGET).await;
    refusal(
        &h,
        restore_request(
            &restore_body(package.id, TARGET, Some(TARGET)),
            Some("restore-key-0002"),
        ),
        StatusCode::FORBIDDEN,
        "Forbidden",
        "PACKAGE_EXPIRED",
    )
    .await;
}
