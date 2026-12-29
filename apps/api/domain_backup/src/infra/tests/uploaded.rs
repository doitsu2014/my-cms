//! The end of an upload is one transaction: written state, package row and audit row come
//! together or not at all, and a reservation that nobody finishes is freed by its expiry.

use super::alloc_support::{afx, audit_rows_total, expires, raw_alloc, seed_alloc, SeedAlloc};
use super::lifecycle_support::{after, life_rig};
use super::support::{count, exec, seed, t0, Seed};
use crate::domain::status::BackupJobStatus;
use crate::handlers::test_support::{assert_error, get, post_json};
use crate::handlers::upload_test_support::{stalled_body, whole_upload, Rig, TARGET};
use crate::package::testkit;
use crate::ports::allocation_store::{AllocationError, AllocationState, AllocationStore};
use crate::ports::audit::{AuditEvent, AuditEventKind, AuditOutcome};
use crate::ports::package_store::{NewPackage, PackageKind};
use axum::http::StatusCode;
use chrono::{Duration, Utc};
use sea_orm::DatabaseConnection;
use serde_json::json;
use uuid::Uuid;

fn package_for(allocation: Uuid, bytes: i64) -> NewPackage {
    NewPackage {
        id: Uuid::new_v4(),
        kind: PackageKind::Uploaded,
        instance_id: TARGET.to_owned(),
        actor_sub: "admin".to_owned(),
        job_id: None,
        allocation_id: allocation,
        sha256: "a".repeat(64),
        bytes,
        manifest: json!({}),
        created_at: t0(),
        expires_at: t0() + Duration::hours(24),
    }
}

fn uploaded_event(package: Uuid) -> AuditEvent {
    AuditEvent {
        occurred_at: t0(),
        actor_sub: Some("admin".to_owned()),
        instance_id: TARGET.to_owned(),
        source_instance_id: None,
        job_id: None,
        package_id: Some(package),
        allocation_id: None,
        operation: "upload".to_owned(),
        event: AuditEventKind::PackageUploaded,
        outcome: AuditOutcome::Success,
        reason_code: None,
        digest: None,
        correlation_id: "test".to_owned(),
    }
}

async fn uploads_audited(conn: &DatabaseConnection) -> i64 {
    let sql = "SELECT COUNT(*)::bigint AS n FROM backup_audit WHERE event = 'package.uploaded'";
    count(conn, sql, vec![]).await
}

async fn packages(conn: &DatabaseConnection) -> i64 {
    let sql = "SELECT COUNT(*)::bigint AS n FROM backup_packages";
    count(conn, sql, vec![]).await
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn mark_uploaded_writes_state_package_and_audit_together() {
    let a = afx().await;
    let two_hours = t0() + Duration::hours(2);
    let row = a.store.register(None, 1000, 1, two_hours).await.unwrap();
    let package = package_for(row.id, 10);
    let event = uploaded_event(package.id);

    a.store
        .mark_uploaded(row.id, row.state_version, package, event)
        .await
        .expect("mark uploaded");

    let stored = raw_alloc(&a.conn, row.id).await.unwrap();
    assert_eq!(stored.state, "written");
    assert_eq!(stored.state_version, row.state_version + 1);
    assert_eq!(stored.bytes_reserved, 10, "the real size");
    assert_eq!(stored.expires_at, expires(), "24 hours, not 2");
    assert_eq!(packages(&a.conn).await, 1);
    assert_eq!(uploads_audited(&a.conn).await, 1);
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn mark_uploaded_on_a_released_row_is_lost() {
    let a = afx().await;
    let row = a.store.register(None, 1000, 1, expires()).await.unwrap();
    a.store.release(row.id, row.state_version).await.unwrap();
    let audited = audit_rows_total(&a.conn).await;

    for version in [row.state_version, row.state_version + 1] {
        let package = package_for(row.id, 10);
        let event = uploaded_event(package.id);
        assert_eq!(
            a.store.mark_uploaded(row.id, version, package, event).await,
            Err(AllocationError::Lost)
        );
    }

    let stored = raw_alloc(&a.conn, row.id).await.unwrap();
    assert_eq!(stored.state, "release_pending");
    assert_eq!(packages(&a.conn).await, 0);
    assert_eq!(audit_rows_total(&a.conn).await, audited);
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn failed_audit_leaves_no_usable_package() {
    let rig = Rig::database("audit-refused").await;
    let row = rig
        .allocs
        .register(None, 1000, 1, Utc::now() + Duration::hours(2))
        .await
        .unwrap();
    let before = rig.allocs.get(row.id).await.unwrap();
    let package = package_for(row.id, 10);
    let id = package.id;
    rig.audit.refuse_uploads(1);

    assert_eq!(
        rig.allocs
            .mark_uploaded(row.id, row.state_version, package, uploaded_event(id))
            .await,
        Err(AllocationError::AuditUnavailable)
    );

    assert_eq!(rig.allocs.get(row.id).await.unwrap(), before);
    assert_eq!(rig.packages.get(id).await.unwrap(), None);
    assert_eq!(packages(rig.conn()).await, 0);
    let request = json!({ "package_id": id, "target_instance_id": TARGET });
    let preflight = rig
        .send(post_json("/backup/preflight", &request.to_string()))
        .await;
    assert_error(
        &preflight,
        StatusCode::NOT_FOUND,
        "NotFound",
        "PACKAGE_NOT_FOUND",
        "preflight",
    );
    let (status, jobs) = rig.send(get("/backup/jobs")).await;
    assert_eq!(status, StatusCode::OK, "{jobs}");
    assert!(!jobs.to_string().contains(&id.to_string()), "{jobs}");
    let download = rig.send(get(&format!("/backup/jobs/{id}/download"))).await;
    assert_error(
        &download,
        StatusCode::NOT_FOUND,
        "NotFound",
        "JOB_NOT_FOUND",
        "download",
    );
}

/// The inspection ends before the row is marked, and a sweep may run in between.
#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn sweeper_between_inspection_and_mark_keeps_a_valid_upload() {
    let rig = Rig::database("sweep-between").await;
    rig.allocs.hold();
    let upload = async { rig.send(whole_upload(testkit::sample_package())).await };
    let sweep = async {
        rig.allocs.wait_held().await;
        rig.sweep_and_clean(Utc::now() + Duration::minutes(5)).await;
        rig.allocs.proceed();
    };
    let ((status, body), ()) = tokio::join!(upload, sweep);

    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(rig.states().await, vec![AllocationState::Written]);
    assert_eq!(packages(rig.conn()).await, 1);
    // The stored package also survives the next sweep.
    rig.sweep_and_clean(Utc::now() + Duration::hours(3)).await;
    assert_eq!(rig.states().await, vec![AllocationState::Written]);
    assert_eq!(rig.stored_files().len(), 1);
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn sweeper_releases_expired_registered_upload() {
    let r = life_rig(10_000).await;
    let row = seed_alloc(r.conn(), SeedAlloc::new(AllocationState::Registered, 100)).await;
    exec(
        r.conn(),
        "UPDATE backup_allocations SET expires_at = $2 WHERE id = $1",
        vec![row.into(), after(7200).into()],
    )
    .await;
    r.put_file(row);

    r.sweeper.sweep(1, after(7199)).await.expect("sweep");
    let kept = raw_alloc(r.conn(), row).await.unwrap();
    assert_eq!(kept.state, "registered", "still running");

    let report = r.sweeper.sweep(1, after(7200)).await.expect("sweep");
    assert_eq!(report.expired, 1);
    let released = raw_alloc(r.conn(), row).await.unwrap();
    assert_eq!(released.state, "release_pending");
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn sweeper_keeps_registered_job_rows() {
    let r = life_rig(10_000).await;
    let mut rows = Vec::new();
    for status in [BackupJobStatus::Running, BackupJobStatus::Failed] {
        let job = seed(r.conn(), Seed::new(&format!("job-{status:?}"), status)).await;
        let row = SeedAlloc::new(AllocationState::Registered, 100).job_id(job);
        rows.push(seed_alloc(r.conn(), row).await);
        if status == BackupJobStatus::Running {
            r.set_deadline(job, after(100 * 3600)).await;
        }
    }

    r.sweeper.sweep(1, after(48 * 3600)).await.expect("sweep");
    for row in rows {
        let kept = raw_alloc(r.conn(), row).await.unwrap();
        assert_eq!(kept.state, "registered");
    }
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn old_route_cut_connection_is_freed_by_expiry() {
    let rig = Rig::database("old-route-cut").await;
    let upload = rig.send(whole_upload(stalled_body(b"PK")));
    // Dropping the request is what the server does when the connection is cut.
    let cut = tokio::time::timeout(std::time::Duration::from_secs(1), upload).await;
    assert!(cut.is_err(), "the body never ends");
    assert_eq!(rig.states().await, vec![AllocationState::Registered]);
    assert_eq!(rig.stored_files().len(), 1);

    rig.sweep_and_clean(Utc::now() + Duration::minutes(121))
        .await;
    assert_eq!(rig.states().await, vec![AllocationState::Deleted]);
    assert!(rig.stored_files().is_empty());
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn old_route_failed_audit_leaves_no_package() {
    let rig = Rig::database("old-route-audit").await;
    rig.audit.refuse_uploads(1);
    let refused = rig.send(whole_upload(testkit::sample_package())).await;
    assert_error(
        &refused,
        StatusCode::SERVICE_UNAVAILABLE,
        "Unavailable",
        "AUDIT_UNAVAILABLE",
        "audit refused",
    );
    assert_eq!(packages(rig.conn()).await, 0);
    assert_eq!(rig.states().await, vec![AllocationState::Deleted]);
    assert!(rig.stored_files().is_empty());
}

/// The commit worked but its answer was lost: the release with the old version must not hit
/// the stored package.
#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn old_route_lost_commit_answer_keeps_the_audited_package() {
    let rig = Rig::database("old-route-lost").await;
    rig.allocs.lose_answers(1);
    let (status, _) = rig.send(whole_upload(testkit::sample_package())).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(rig.states().await, vec![AllocationState::Written]);
    assert_eq!(packages(rig.conn()).await, 1);
    assert_eq!(uploads_audited(rig.conn()).await, 1);
    assert_eq!(rig.stored_files().len(), 1);
}
