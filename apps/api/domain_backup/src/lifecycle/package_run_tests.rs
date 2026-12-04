//! Worker tests for real backups and restores (R5, R9, R10; AC9, AC18, AC19). No Docker: the
//! job, allocation, package and restore ports are in-memory doubles with the real semantics.

use std::sync::Arc;

use chrono::Duration as ChronoDuration;
use uuid::Uuid;

use crate::domain::status::BackupJobStatus;
use crate::lifecycle::test_support::{
    new_log, t0, Act, FakeClock, MemAllocStore, MemJobStore, MemPackageStore, PolicyDouble,
    PolicyMode, Script, ScriptedAdapter, ScriptedRestore, INSTANCE,
};
use crate::lifecycle::worker::{RunOutcome, Worker, WorkerConfig};
use crate::ports::job_store::{ComponentName, ComponentOutcome, JobStep, ReasonCode};
use crate::ports::package_store::PackageKind;

const TARGET: &str = "local-1";

struct H {
    jobs: Arc<MemJobStore>,
    allocs: Arc<MemAllocStore>,
    packages: Arc<MemPackageStore>,
    restore: Arc<ScriptedRestore>,
    capture: Arc<ScriptedAdapter>,
    worker: Worker,
}

fn harness(script: Script, plan: Vec<(&'static str, usize, Act)>) -> H {
    let log = new_log();
    let clock = FakeClock::new(t0());
    let jobs = MemJobStore::new(clock.clone(), log.clone());
    let allocs = MemAllocStore::new(log.clone());
    let packages = MemPackageStore::new();
    let restore = ScriptedRestore::new(plan);
    let capture = ScriptedAdapter::new(script);
    let worker = Worker::new(
        jobs.clone(),
        allocs.clone(),
        capture.clone(),
        PolicyDouble::new(PolicyMode::Allow),
        clock,
        WorkerConfig::new(1),
    )
    .with_packages(packages.clone())
    .with_restore(restore.clone());
    H {
        jobs,
        allocs,
        packages,
        restore,
        capture,
        worker,
    }
}

fn restore_job(h: &H) -> Uuid {
    let package =
        h.packages
            .seed_preflighted(TARGET, Uuid::new_v4(), t0() + ChronoDuration::hours(24));
    h.jobs.seed_operation(INSTANCE, "restore", Some(package))
}

#[tokio::test]
async fn a_real_backup_ends_succeeded_with_its_package() {
    let h = harness(Script::Package, vec![]);
    let id = h.jobs.seed_operation(INSTANCE, "backup", None);
    let outcome = h.worker.run_next().await.unwrap();
    assert_eq!(outcome, RunOutcome::Succeeded { job_id: id });
    let row = h.jobs.row(id);
    assert_eq!(row.status, BackupJobStatus::Succeeded);
    assert_eq!(row.step.as_deref(), Some("package"));
    assert!(row.reason_code.is_none());
    let packages = h.packages.all();
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].kind, PackageKind::Created);
    assert_eq!(packages[0].job_id, Some(id));
    assert_eq!(row.package_id, Some(packages[0].id));
    assert_eq!(packages[0].sha256, "a".repeat(64));
    assert_eq!(h.jobs.steps(), vec![JobStep::Capture]);
    // The 30-day package allocation is kept (written), not released.
    assert_eq!(h.allocs.live_for(id).len(), 1);
}

#[tokio::test]
async fn a_failed_capture_fails_the_backup_and_releases_the_allocation() {
    let h = harness(Script::Fail, vec![]);
    let id = h.jobs.seed_operation(INSTANCE, "backup", None);
    let outcome = h.worker.run_next().await.unwrap();
    assert_eq!(
        outcome,
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::AdapterError
        }
    );
    assert!(h.packages.all().is_empty());
    assert!(h.allocs.live_for(id).is_empty());
}

/// AC8: a Storage outage ends the job `STORAGE_UNAVAILABLE`, not `ADAPTER_ERROR`.
#[tokio::test]
async fn a_storage_outage_fails_the_backup_with_storage_unavailable() {
    let h = harness(Script::FailStorage, vec![]);
    let id = h.jobs.seed_operation(INSTANCE, "backup", None);
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::StorageUnavailable
        }
    );
    assert!(h.packages.all().is_empty());
    assert!(h.allocs.live_for(id).is_empty());
}

#[tokio::test]
async fn a_capture_without_a_package_is_an_adapter_error_not_a_success() {
    let h = harness(Script::Ok, vec![]); // the legacy fixture shape: no package
    let id = h.jobs.seed_operation(INSTANCE, "backup", None);
    let outcome = h.worker.run_next().await.unwrap();
    assert_eq!(
        outcome,
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::AdapterError
        }
    );
    assert_eq!(h.jobs.row(id).status, BackupJobStatus::Failed);
}

#[tokio::test]
async fn a_package_that_cannot_be_indexed_fails_the_backup() {
    let h = harness(Script::Package, vec![]);
    h.packages.fail_inserts();
    let id = h.jobs.seed_operation(INSTANCE, "backup", None);
    let outcome = h.worker.run_next().await.unwrap();
    assert_eq!(
        outcome,
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::PersistenceError
        }
    );
    assert!(h.allocs.live_for(id).is_empty());
}

#[tokio::test]
async fn a_restore_runs_recovery_point_apply_and_verify_in_order() {
    let h = harness(Script::Package, vec![]);
    let id = restore_job(&h);
    let outcome = h.worker.run_next().await.unwrap();
    assert_eq!(outcome, RunOutcome::Succeeded { job_id: id });
    assert_eq!(
        h.jobs.steps(),
        vec![
            JobStep::RecoveryPoint,
            JobStep::DbApply,
            JobStep::StorageApply,
            JobStep::Verify
        ]
    );
    assert_eq!(
        h.restore.calls(),
        vec!["open", "apply_db", "apply_storage", "verify", "close"]
    );
    let row = h.jobs.row(id);
    assert_eq!(row.status, BackupJobStatus::Succeeded);
    assert!(row.components.recovery_point_id().is_some());
    let recovery = h
        .packages
        .all()
        .into_iter()
        .find(|p| p.kind == PackageKind::RecoveryPoint)
        .expect("recovery point indexed");
    assert_eq!(recovery.job_id, Some(id));
    assert_eq!(
        row.components.recovery_point_id(),
        Some(recovery.id.to_string().as_str())
    );
    // The recovery point is captured from the target, not the package source.
    assert_eq!(h.capture.contexts()[0].instance_id, TARGET);
}

#[tokio::test]
async fn a_restore_needs_a_passed_preflight_for_this_exact_target() {
    for verdict in [None, Some(("other-target", true)), Some((TARGET, false))] {
        let h = harness(Script::Package, vec![]);
        let id = restore_job(&h);
        let package = h.jobs.row(id).package_id.unwrap();
        h.packages.set_verdict(
            package,
            verdict.map(
                |(target, passed)| crate::ports::package_store::PreflightVerdict {
                    status: if passed {
                        crate::ports::package_store::PreflightStatus::Passed
                    } else {
                        crate::ports::package_store::PreflightStatus::Rejected
                    },
                    target: target.to_owned(),
                    reason_code: None,
                    report: None,
                },
            ),
        );
        let outcome = h.worker.run_next().await.unwrap();
        assert_eq!(
            outcome,
            RunOutcome::Failed {
                job_id: id,
                reason: ReasonCode::PreflightRequired
            },
            "{verdict:?}"
        );
        assert!(h.restore.calls().is_empty(), "the target is never touched");
        assert_eq!(h.capture.calls(), 0);
    }
}

#[tokio::test]
async fn an_expired_or_missing_package_fails_the_restore_without_touching_the_target() {
    let h = harness(Script::Package, vec![]);
    let package =
        h.packages
            .seed_preflighted(TARGET, Uuid::new_v4(), t0() - ChronoDuration::seconds(1));
    let expired = h.jobs.seed_operation(INSTANCE, "restore", Some(package));
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: expired,
            reason: ReasonCode::PackageExpired
        }
    );
    let missing = h
        .jobs
        .seed_operation("local-2", "restore", Some(Uuid::new_v4()));
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: missing,
            reason: ReasonCode::PackageExpired
        }
    );
    assert!(h.restore.calls().is_empty());
}

#[tokio::test]
async fn a_failed_recovery_point_leaves_the_target_untouched() {
    let h = harness(Script::Fail, vec![]);
    let id = restore_job(&h);
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::AdapterError
        }
    );
    assert!(h.restore.calls().is_empty());
    assert_eq!(h.jobs.steps(), vec![JobStep::RecoveryPoint]);
    assert!(h.allocs.live_for(id).is_empty());
}

#[tokio::test]
async fn a_storage_outage_at_the_recovery_point_leaves_the_target_untouched() {
    let h = harness(Script::FailStorage, vec![]);
    let id = restore_job(&h);
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::StorageUnavailable
        }
    );
    assert!(h.restore.calls().is_empty());
    assert_eq!(h.jobs.steps(), vec![JobStep::RecoveryPoint]);
    assert!(h.allocs.live_for(id).is_empty());
}

#[tokio::test]
async fn a_package_that_fails_verification_never_reaches_the_apply_steps() {
    let h = harness(Script::Package, vec![("open", 1, Act::Checksum)]);
    let id = restore_job(&h);
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::ChecksumMismatch
        }
    );
    assert_eq!(h.restore.calls(), vec!["open", "close"]);
    assert_eq!(h.jobs.steps(), vec![JobStep::RecoveryPoint]);
    assert!(h.allocs.live_for(id).is_empty());
}

/// AC18: a failure in `storage_apply` rolls back to the recovery point.
#[tokio::test]
async fn a_failed_storage_apply_rolls_back_and_the_job_fails_rolled_back() {
    let h = harness(Script::Package, vec![("apply_storage", 1, Act::Fail)]);
    let id = restore_job(&h);
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::RolledBack
        }
    );
    assert_eq!(
        h.restore.calls(),
        vec![
            "open",
            "apply_db",
            "apply_storage",
            "close",
            "open",
            "apply_db",
            "apply_storage",
            "verify",
            "close"
        ]
    );
    assert_eq!(
        h.jobs.steps(),
        vec![
            JobStep::RecoveryPoint,
            JobStep::DbApply,
            JobStep::StorageApply,
            JobStep::Rollback
        ]
    );
    let row = h.jobs.row(id);
    assert_eq!(row.status, BackupJobStatus::Failed);
    let state = |name| {
        row.components
            .0
            .iter()
            .find(|c| c.name == name)
            .map(|c| (c.state, c.reason_code.clone()))
    };
    assert_eq!(
        state(ComponentName::Storage),
        Some((ComponentOutcome::Failed, Some("RESTORE_FAILED".to_owned())))
    );
    assert_eq!(
        state(ComponentName::RecoveryPoint),
        Some((ComponentOutcome::Restored, None))
    );
    // The target matches the recovery point again: its allocation is released.
    assert!(h.allocs.live_for(id).is_empty());
}

#[tokio::test]
async fn a_failed_verification_also_rolls_back() {
    let h = harness(Script::Package, vec![("verify", 1, Act::Fail)]);
    let id = restore_job(&h);
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::RolledBack
        }
    );
    let row = h.jobs.row(id);
    let database = row
        .components
        .0
        .iter()
        .find(|c| c.name == ComponentName::Database)
        .unwrap();
    assert_eq!(database.state, ComponentOutcome::Failed);
    assert_eq!(database.reason_code.as_deref(), Some("VERIFY_FAILED"));
}

/// AC18: a failing rollback ends `recovery-required` and keeps the recovery point.
#[tokio::test]
async fn a_failed_rollback_ends_recovery_required_and_keeps_the_recovery_point() {
    let h = harness(
        Script::Package,
        vec![("apply_db", 1, Act::Fail), ("apply_db", 2, Act::Fail)],
    );
    let id = restore_job(&h);
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::RecoveryRequired { job_id: id }
    );
    let row = h.jobs.row(id);
    assert_eq!(row.status, BackupJobStatus::RecoveryRequired);
    assert_eq!(row.reason_code.as_deref(), Some("ROLLBACK_FAILED"));
    assert_eq!(row.step.as_deref(), Some("rollback"));
    assert!(row.components.recovery_point_id().is_some());
    assert_eq!(h.allocs.live_for(id).len(), 1, "the recovery point is kept");
    let recovery = h
        .packages
        .all()
        .into_iter()
        .any(|p| p.kind == PackageKind::RecoveryPoint);
    assert!(recovery);
}

/// R9: a timeout in an apply step counts as a failure and goes to rollback.
#[tokio::test(start_paused = true)]
async fn a_timeout_in_an_apply_step_goes_to_rollback() {
    let h = harness(Script::Package, vec![("apply_db", 1, Act::Hang)]);
    let id = restore_job(&h);
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::RolledBack
        }
    );
    assert_eq!(h.jobs.steps().last(), Some(&JobStep::Rollback));
}

#[tokio::test]
async fn a_job_taken_over_between_steps_stops_without_further_target_writes() {
    let h = harness(Script::Package, vec![]);
    h.jobs.lose_at(JobStep::StorageApply);
    let id = restore_job(&h);
    assert_eq!(
        h.worker.run_next().await.unwrap(),
        RunOutcome::Lost { job_id: id }
    );
    // The database apply already ran; nothing after the lost step did.
    assert_eq!(h.restore.calls(), vec!["open", "apply_db", "close"]);
}

#[tokio::test]
async fn a_restore_without_an_adapter_fails_closed() {
    let log = new_log();
    let clock = FakeClock::new(t0());
    let jobs = MemJobStore::new(clock.clone(), log.clone());
    let worker = Worker::new(
        jobs.clone(),
        MemAllocStore::new(log),
        ScriptedAdapter::new(Script::Package),
        PolicyDouble::new(PolicyMode::Allow),
        clock,
        WorkerConfig::new(1),
    );
    let id = jobs.seed_operation(INSTANCE, "restore", Some(Uuid::new_v4()));
    assert_eq!(
        worker.run_next().await.unwrap(),
        RunOutcome::Failed {
            job_id: id,
            reason: ReasonCode::PersistenceError
        }
    );
}
