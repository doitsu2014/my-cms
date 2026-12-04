//! Package and restore lifecycle contracts on PostgreSQL (Step 7b): an unowned package file
//! survives reconcile and sweep until it expires (G1), a restore past its recovery point ends
//! in `recovery-required` after a crash or a deadline (AC19, G4), retention purges package rows
//! before their job and allocation, and an upload shrinks its reservation.

use super::alloc_support::{afx, raw_alloc, seed_alloc, SeedAlloc, INSTANCE};
use super::http_api::{admin, body, config, test_domain_context};
use super::lifecycle_support::{after, life_rig, LifeRig};
use super::support::{count, exec, fx, pg, raw_job, seed, t0, Seed};
use crate::domain::status::BackupJobStatus;
use crate::infra::db_audit_sink::DbAuditSink;
use crate::infra::db_retention_store::DbRetentionStore;
use crate::ports::allocation_store::{AllocationState, AllocationStore};
use crate::ports::audit::AuditSink;
use crate::ports::retention_store::RetentionStore;
use chrono::{DateTime, Duration, Utc};
use sea_orm::ConnectionTrait;
use std::sync::Arc;
use uuid::Uuid;

pub(super) async fn seed_package(
    conn: &impl ConnectionTrait,
    kind: &str,
    job: Option<Uuid>,
    allocation: Uuid,
    expires_at: DateTime<Utc>,
) -> Uuid {
    let id = Uuid::new_v4();
    exec(
        conn,
        "INSERT INTO backup_packages (id, kind, instance_id, actor_sub, job_id, allocation_id, \
         sha256, bytes, manifest, created_at, expires_at) \
         VALUES ($1, $2, $3, 'seed-actor', $4, $5, $6, 10, '{}'::jsonb, $7, $8)",
        vec![
            id.into(),
            kind.into(),
            INSTANCE.into(),
            job.into(),
            allocation.into(),
            "a".repeat(64).into(),
            t0().into(),
            expires_at.into(),
        ],
    )
    .await;
    id
}

async fn package_exists(conn: &impl ConnectionTrait, id: Uuid) -> bool {
    count(
        conn,
        "SELECT COUNT(*)::bigint AS n FROM backup_packages WHERE id = $1",
        vec![id.into()],
    )
    .await
        == 1
}

/// A running restore job at `step`, claimed in epoch 1.
async fn restore_job(r: &LifeRig, step: &'static str, deadline: DateTime<Utc>) -> Uuid {
    let seed_row = Seed::new(&format!("restore-{step}"), BackupJobStatus::Running).version(4);
    let job = seed(r.conn(), seed_row.restore(step)).await;
    r.set_deadline(job, deadline).await;
    job
}

async fn set_alloc_expiry(r: &LifeRig, id: Uuid, at: DateTime<Utc>) {
    exec(
        r.conn(),
        "UPDATE backup_allocations SET expires_at = $2 WHERE id = $1",
        vec![id.into(), at.into()],
    )
    .await;
}

// ------------------------------------------------------------------ G1: unowned packages

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn g1_unowned_package_allocation_survives_reconcile_and_sweep_until_it_expires() {
    let r = life_rig(10_000).await;
    let alloc = seed_alloc(r.conn(), SeedAlloc::new(AllocationState::Written, 100)).await;
    r.put_file(alloc);
    set_alloc_expiry(&r, alloc, after(3600)).await;
    seed_package(r.conn(), "uploaded", None, alloc, after(3600)).await;

    r.reconciler
        .reconcile(2, after(60))
        .await
        .expect("reconcile");
    r.sweeper.sweep(2, after(60)).await.expect("sweep");
    let kept = raw_alloc(r.conn(), alloc).await.unwrap();
    assert_eq!(
        kept.state, "written",
        "an unexpired uploaded package is not released"
    );
    assert!(r.has_file(alloc));

    let swept = r
        .sweeper
        .sweep(2, after(3601))
        .await
        .expect("sweep after expiry");
    assert_eq!(swept.expired, 1);
    assert_eq!(
        raw_alloc(r.conn(), alloc).await.unwrap().state,
        "release_pending"
    );
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn g1_unowned_written_allocation_without_a_package_row_is_released() {
    let r = life_rig(10_000).await;
    let alloc = seed_alloc(r.conn(), SeedAlloc::new(AllocationState::Written, 100)).await;
    r.put_file(alloc);
    set_alloc_expiry(&r, alloc, after(3600)).await;

    r.sweeper.sweep(2, after(60)).await.expect("sweep");
    assert_eq!(
        raw_alloc(r.conn(), alloc).await.unwrap().state,
        "release_pending"
    );
}

// ------------------------------------------------- AC19 and G4: restore past recovery point

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn ac19_restart_during_a_restore_ends_recovery_required_only_after_the_target_may_have_changed(
) {
    let r = life_rig(10_000).await;
    let mut touched = Vec::new();
    for step in ["db_apply", "storage_apply", "verify", "rollback"] {
        touched.push((step, restore_job(&r, step, after(600)).await));
    }
    let before = restore_job(&r, "recovery_point", after(600)).await;

    r.reconciler
        .reconcile(2, after(1))
        .await
        .expect("reconcile");

    for (step, job) in touched {
        let row = raw_job(r.conn(), job).await.unwrap();
        assert_eq!(row.status, "recovery-required", "step {step}");
        assert_eq!(
            row.reason_code.as_deref(),
            Some("INTERRUPTED_AFTER_TARGET_CHANGE"),
            "step {step}"
        );
        assert!(row.finished_at.is_some());
    }
    let row = raw_job(r.conn(), before).await.unwrap();
    assert_eq!(
        row.status, "failed",
        "a restore that never reached the target is plainly failed"
    );
    assert_eq!(row.reason_code.as_deref(), Some("INTERRUPTED_RESTART"));
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn g4_a_restore_past_its_deadline_is_recovery_required_unless_the_target_is_untouched() {
    let r = life_rig(10_000).await;
    let applying = restore_job(&r, "storage_apply", after(600)).await;
    let early = restore_job(&r, "recovery_point", after(600)).await;

    let report = r.sweeper.sweep(1, after(600)).await.expect("sweep");
    assert_eq!(report.deadlines, 2);

    let row = raw_job(r.conn(), applying).await.unwrap();
    assert_eq!(row.status, "recovery-required");
    assert_eq!(
        row.reason_code.as_deref(),
        Some("INTERRUPTED_AFTER_TARGET_CHANGE")
    );
    let row = raw_job(r.conn(), early).await.unwrap();
    assert_eq!(row.status, "failed");
    assert_eq!(row.reason_code.as_deref(), Some("DEADLINE_EXCEEDED"));
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn a_recovery_point_allocation_is_kept_while_its_restore_is_recovery_required() {
    let r = life_rig(10_000).await;
    let job = seed(
        r.conn(),
        Seed::new(INSTANCE, BackupJobStatus::RecoveryRequired)
            .restore("verify")
            .reason("INTERRUPTED_AFTER_TARGET_CHANGE"),
    )
    .await;
    let alloc = seed_alloc(
        r.conn(),
        SeedAlloc::new(AllocationState::Written, 100).job_id(job),
    )
    .await;
    r.put_file(alloc);
    set_alloc_expiry(&r, alloc, after(3600)).await;
    seed_package(r.conn(), "recovery_point", Some(job), alloc, after(3600)).await;

    r.sweeper.sweep(2, after(60)).await.expect("sweep");
    assert_eq!(raw_alloc(r.conn(), alloc).await.unwrap().state, "written");
    assert!(r.has_file(alloc));
}

// -------------------------------------------------------------------------------- retention

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn retention_deletes_package_rows_before_their_job_and_allocation_and_spares_the_rest() {
    let f = fx().await;
    let conn = f.conn.clone();
    let now = t0() + Duration::days(31);
    let old = now - Duration::days(31);
    let sink: Arc<dyn AuditSink> = Arc::new(DbAuditSink::new(conn.clone()));
    let store = DbRetentionStore::new(conn.clone(), sink, INSTANCE);

    // A finished job with a deleted allocation and the package row that references both.
    let job = seed(
        &conn,
        Seed::new("ret-job", BackupJobStatus::Failed).created_at(old),
    )
    .await;
    let alloc = seed_alloc(
        &conn,
        SeedAlloc::new(AllocationState::Deleted, 10).job_id(job),
    )
    .await;
    let created = seed_package(&conn, "created", Some(job), alloc, old).await;
    // An expired upload whose file is gone, and one whose file is still there.
    let gone = seed_alloc(&conn, SeedAlloc::new(AllocationState::Deleted, 10)).await;
    let expired_upload = seed_package(&conn, "uploaded", None, gone, old).await;
    let live = seed_alloc(&conn, SeedAlloc::new(AllocationState::Written, 10)).await;
    let live_upload = seed_package(&conn, "uploaded", None, live, old).await;
    // A restore waiting for an operator is never purged, nor its recovery point.
    let waiting = seed(
        &conn,
        Seed::new("ret-wait", BackupJobStatus::RecoveryRequired)
            .restore("verify")
            .reason("INTERRUPTED_AFTER_TARGET_CHANGE")
            .created_at(old),
    )
    .await;
    let rp_alloc = seed_alloc(
        &conn,
        SeedAlloc::new(AllocationState::Written, 10).job_id(waiting),
    )
    .await;
    let recovery_point = seed_package(&conn, "recovery_point", Some(waiting), rp_alloc, old).await;

    let report = store.purge_retained(now).await.expect("purge");

    assert_eq!(report.jobs_purged, 1);
    assert!(raw_job(&conn, job).await.is_none());
    assert!(raw_alloc(&conn, alloc).await.is_none());
    assert!(!package_exists(&conn, created).await);
    assert!(!package_exists(&conn, expired_upload).await);
    assert!(
        package_exists(&conn, live_upload).await,
        "its file is not deleted yet"
    );
    assert!(raw_job(&conn, waiting).await.is_some());
    assert!(package_exists(&conn, recovery_point).await);
}

// ------------------------------------------------------------------------- reservation size

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn mark_written_sized_shrinks_the_reservation_and_never_grows_it() {
    let a = afx().await;
    let small = a
        .store
        .register(None, 1000, 1, t0() + Duration::hours(1))
        .await
        .expect("register");
    a.store
        .mark_written_sized(small.id, small.state_version, 10)
        .await
        .expect("mark");
    let row = raw_alloc(&a.conn, small.id).await.unwrap();
    assert_eq!((row.state.as_str(), row.bytes_reserved), ("written", 10));

    let big = a
        .store
        .register(None, 1000, 1, t0() + Duration::hours(1))
        .await
        .expect("register");
    a.store
        .mark_written_sized(big.id, big.state_version, 5000)
        .await
        .expect("mark");
    assert_eq!(
        raw_alloc(&a.conn, big.id).await.unwrap().bytes_reserved,
        1000
    );
}

// ------------------------------------------------------------------ accepted restore (HTTP)

fn restore_request(key: &str, package: Uuid) -> axum::http::Request<axum::body::Body> {
    axum::http::Request::builder()
        .method("POST")
        .uri("/backup/restore")
        .header(axum::http::header::HOST, "localhost:8989")
        .header("Origin", "http://localhost:3002")
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .header("Idempotency-Key", key)
        .extension(admin())
        .body(axum::body::Body::from(
            serde_json::json!({
                "package_id": package,
                "target_instance_id": "local-1",
                "confirm_target": "local-1",
            })
            .to_string(),
        ))
        .unwrap()
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn restore_is_accepted_once_replays_on_the_same_key_and_is_busy_for_another() {
    use crate::service::DomainBackupService;
    use domain_interface::DomainService;
    use tower::ServiceExt;

    let db = crate::test_db::backup_test_db().await;
    let temp = super::fs_support::TempDir::new("restore-accept");
    let service = DomainBackupService::new(config(&temp.root()));
    let ctx = test_domain_context(db.conn.clone());
    service.startup_health(&ctx).await.unwrap();
    let app = service
        .register_routes(&ctx)
        .remove(0)
        .router
        .with_state(ctx.clone());

    let alloc = seed_alloc(&db.conn, SeedAlloc::new(AllocationState::Written, 10)).await;
    let package = seed_package(
        &db.conn,
        "uploaded",
        None,
        alloc,
        Utc::now() + Duration::hours(2),
    )
    .await;
    exec(
        &db.conn,
        "UPDATE backup_packages SET preflight_status = 'passed', preflight_target = 'local-1', \
         manifest = '{\"source\":{\"instance_id\":\"src-1\",\"label\":\"Src\",\"environment\":\"local\"}}' \
         WHERE id = $1",
        vec![package.into()],
    )
    .await;

    let first = app
        .clone()
        .oneshot(restore_request("restore-key-0000001", package))
        .await
        .unwrap();
    assert!(first.headers().get("Idempotent-Replay").is_none());
    let (status, created) = body(first).await;
    assert_eq!(status, axum::http::StatusCode::ACCEPTED, "{created}");
    assert_eq!(created["job"]["status"], "queued");
    let id = created["job"]["id"].as_str().unwrap().to_owned();

    let replay = app
        .clone()
        .oneshot(restore_request("restore-key-0000001", package))
        .await
        .unwrap();
    assert_eq!(
        replay
            .headers()
            .get("Idempotent-Replay")
            .map(|v| v.as_bytes()),
        Some(&b"true"[..])
    );
    let (status, again) = body(replay).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(again["job"]["id"], id.as_str());

    let busy = app
        .clone()
        .oneshot(restore_request("restore-key-0000002", package))
        .await
        .unwrap();
    let (status, error) = body(busy).await;
    assert_eq!(status, axum::http::StatusCode::CONFLICT, "{error}");
    assert_eq!(error["reason_code"], "INSTANCE_BUSY");

    let events: Vec<String> = db
        .conn
        .query_all(pg(
            "SELECT event FROM backup_audit WHERE package_id = $1 ORDER BY occurred_at, event",
            vec![package.into()],
        ))
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get::<String>("", "event").unwrap())
        .collect();
    assert!(
        events.iter().any(|e| e == "restore.confirmed"),
        "{events:?}"
    );
    let jobs = count(
        &db.conn,
        "SELECT COUNT(*)::bigint AS n FROM backup_jobs WHERE operation = 'restore' AND package_id = $1",
        vec![package.into()],
    )
    .await;
    assert_eq!(jobs, 1, "one restore job for the package");
}

/// AC30 (Postman): a `created` package (kind of the package a backup job made) is restorable
/// through the same endpoint; only an `uploaded` one was covered before.
#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn restore_accepts_a_created_package() {
    use crate::service::DomainBackupService;
    use domain_interface::DomainService;
    use tower::ServiceExt;

    let db = crate::test_db::backup_test_db().await;
    let temp = super::fs_support::TempDir::new("restore-created");
    let service = DomainBackupService::new(config(&temp.root()));
    let ctx = test_domain_context(db.conn.clone());
    service.startup_health(&ctx).await.unwrap();
    let app = service
        .register_routes(&ctx)
        .remove(0)
        .router
        .with_state(ctx.clone());
    let alloc = seed_alloc(&db.conn, SeedAlloc::new(AllocationState::Written, 10)).await;
    let package = seed_package(
        &db.conn,
        "created",
        None,
        alloc,
        Utc::now() + Duration::days(30),
    )
    .await;
    exec(
        &db.conn,
        "UPDATE backup_packages SET preflight_status = 'passed', preflight_target = 'local-1', \
         manifest = '{\"source\":{\"instance_id\":\"local-1\",\"label\":\"L\",\"environment\":\"local\"}}' \
         WHERE id = $1",
        vec![package.into()],
    )
    .await;
    let response = app
        .oneshot(restore_request("restore-key-created1", package))
        .await
        .unwrap();
    let (status, created) = body(response).await;
    assert_eq!(status, axum::http::StatusCode::ACCEPTED, "{created}");
    assert_eq!(created["job"]["status"], "queued");
}
