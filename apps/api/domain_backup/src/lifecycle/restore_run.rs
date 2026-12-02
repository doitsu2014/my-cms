//! The restore branch of the worker (R9, R10): recovery point, apply the package, verify, and
//! roll back to the recovery point on any failure.
//!
//! Order and state, per job:
//! 1. `recovery_point`: capture the target into a recovery package (the same capture adapter as a
//!    backup). The package is opened and verified here too. Nothing is written to the target yet, so
//!    any failure ends `failed`.
//! 2. `db_apply`, `storage_apply`, `verify`: the target changes. Each step gets its own deadline
//!    budget (`set_step`). A failure, a timeout or a failed verification goes to `rollback`.
//! 3. `rollback`: apply the recovery package the same way. Success ends `failed` (`ROLLED_BACK`),
//!    failure ends `recovery-required` (`ROLLBACK_FAILED`); the recovery point is kept either way
//!    until its own expiry.
//!
//! A crash or deadline after step 1 is handled by the reconciler and the sweeper
//! (`JobRow::target_touched`), never by this code.

use std::future::Future;
use std::time::Duration;

use chrono::Duration as ChronoDuration;
use uuid::Uuid;

use super::worker::{RunOutcome, Worker};
use crate::domain::status::BackupJobStatus;
use crate::ports::allocation_store::{Allocation, AllocationError, BudgetKind};
use crate::ports::audit::{AuditEvent, AuditEventKind, AuditOutcome};
use crate::ports::capture::CaptureContext;
use crate::ports::fixture_storage::StorageKey;
use crate::ports::job_store::{
    ComponentName, ComponentOutcome, ComponentState, Components, JobRow, JobStep, ReasonCode,
    TransitionResult,
};
use crate::ports::package_store::{PackageKind, PackageRow, PreflightStatus};
use crate::ports::restore::{RestoreAdapter, RestoreError, RestoreWork};

/// Why the target-changing steps ended.
enum Applied {
    Done,
    /// The failing step and the component reason to record.
    Failed(&'static str),
}

/// One step under its own budget; a timeout is a failure (the future is dropped, which kills
/// the adapter's child processes).
async fn bounded<T>(
    budget: Duration,
    step: impl Future<Output = Result<T, RestoreError>>,
) -> Result<T, RestoreError> {
    tokio::time::timeout(budget, step)
        .await
        .unwrap_or(Err(RestoreError::Failed))
}

impl Worker {
    pub(super) async fn execute_restore(&self, current: JobRow) -> RunOutcome {
        let id = current.id;
        let (Some(packages), Some(restore)) = (self.packages.as_ref(), self.restore.as_ref())
        else {
            return self.fail(current, ReasonCode::PersistenceError, None).await;
        };
        // The input package: unexpired and preflighted for exactly this target.
        let Some(package_id) = current.package_id else {
            return self.fail(current, ReasonCode::PersistenceError, None).await;
        };
        let package: PackageRow = match packages.get(package_id).await {
            Ok(Some(row)) => row,
            Ok(None) => return self.fail(current, ReasonCode::PackageExpired, None).await,
            Err(_) => return self.fail(current, ReasonCode::PersistenceError, None).await,
        };
        if package.is_expired(self.clock.now()) {
            return self.fail(current, ReasonCode::PackageExpired, None).await;
        }
        let verdict_ok = package.preflight.as_ref().is_some_and(|v| {
            v.status == PreflightStatus::Passed && v.target == current.instance_id
        });
        if !verdict_ok {
            return self
                .fail(current, ReasonCode::PreflightRequired, None)
                .await;
        }
        let input_key = StorageKey::from_allocation_id(package.allocation_id);

        // Step 1: recovery point (target untouched).
        if !self.step(&current, JobStep::RecoveryPoint, None).await {
            return RunOutcome::Lost { job_id: id };
        }
        let (recovery_alloc, recovery_package) = match self
            .capture_recovery_point(&current, packages.as_ref())
            .await
        {
            Ok(pair) => pair,
            Err((reason, alloc)) => {
                return match alloc {
                    Some(alloc) => self.fail_with_allocation(current, reason, alloc).await,
                    None => self.fail(current, reason, None).await,
                }
            }
        };
        let recovery_id = recovery_package.0;
        let recovery_key = StorageKey::from_allocation_id(recovery_alloc.id);
        let mut components = Components(vec![ComponentState {
            package_id: Some(recovery_id.to_string()),
            ..ComponentState::new(
                ComponentName::RecoveryPoint,
                ComponentOutcome::Captured,
                None,
            )
        }]);
        self.audit(
            &current,
            AuditEventKind::RecoveryPointCreated,
            AuditOutcome::Success,
            None,
            Some(recovery_id),
        )
        .await;

        let work = RestoreWork {
            id: Uuid::new_v4(),
            target_instance: current.instance_id.clone(),
        };
        let budget = self.config.deadline;
        // Verify and decrypt the input before the target is touched.
        match bounded(budget, restore.open(&work, &input_key, &package.sha256)).await {
            Ok(()) => {}
            Err(error) => {
                restore.close(&work).await;
                let reason = match error {
                    RestoreError::ChecksumMismatch => ReasonCode::ChecksumMismatch,
                    RestoreError::PackageRejected | RestoreError::Failed => {
                        ReasonCode::RestoreFailed
                    }
                    RestoreError::Unavailable => ReasonCode::StorageUnavailable,
                };
                return self
                    .fail_with_allocation(current, reason, recovery_alloc)
                    .await;
            }
        }

        // Steps 2-4: from here the target may change; the recovery point is on the job.
        let applied = self
            .apply(&current, restore.as_ref(), &work, &mut components)
            .await;
        restore.close(&work).await;
        let applied = match applied {
            Ok(applied) => applied,
            Err(()) => return RunOutcome::Lost { job_id: id },
        };
        match applied {
            Applied::Done => {
                match self
                    .transition_retry_with(
                        &current,
                        BackupJobStatus::Succeeded,
                        None,
                        Some(components),
                        None,
                        Some(JobStep::Verify),
                    )
                    .await
                {
                    Ok(TransitionResult::Applied) => RunOutcome::Succeeded { job_id: id },
                    Ok(TransitionResult::Lost) => RunOutcome::Lost { job_id: id },
                    Err(_) => RunOutcome::Stalled { job_id: id },
                }
            }
            Applied::Failed(component_reason) => {
                self.rollback(
                    current,
                    restore.as_ref(),
                    &recovery_key,
                    &recovery_package.1,
                    recovery_alloc,
                    components,
                    component_reason,
                )
                .await
            }
        }
    }

    /// `set_step` for a restore; `false` when the job is no longer ours.
    async fn step(&self, job: &JobRow, step: JobStep, components: Option<Components>) -> bool {
        matches!(
            self.jobs
                .set_step(
                    job.id,
                    job.state_version,
                    step,
                    self.config.deadline,
                    components,
                )
                .await,
            Ok(TransitionResult::Applied)
        )
    }

    /// Capture the target into a registered allocation and index it as a `recovery_point`.
    #[allow(clippy::result_large_err)]
    async fn capture_recovery_point(
        &self,
        job: &JobRow,
        packages: &dyn crate::ports::package_store::PackageStore,
    ) -> Result<(Allocation, (Uuid, String)), (ReasonCode, Option<Allocation>)> {
        let expires = self
            .clock
            .now()
            .checked_add_signed(
                ChronoDuration::from_std(self.config.package_ttl).unwrap_or(ChronoDuration::MAX),
            )
            .ok_or((ReasonCode::PersistenceError, None))?;
        let mut allocation = match self
            .allocations
            .register(
                Some(job.id),
                self.config.package_reserve_bytes,
                job.epoch,
                expires,
            )
            .await
        {
            Ok(allocation) => allocation,
            Err(AllocationError::BudgetExceeded(BudgetKind::PerAllocation | BudgetKind::Total)) => {
                return Err((ReasonCode::AllocationLimit, None))
            }
            Err(_) => return Err((ReasonCode::PersistenceError, None)),
        };
        let ctx = CaptureContext {
            job_id: job.id,
            instance_id: job.instance_id.clone(),
            correlation_id: job.correlation_id.clone(),
            storage_key: allocation.storage_key.clone(),
        };
        let outcome =
            match tokio::time::timeout(self.config.deadline, self.adapter.capture(&ctx)).await {
                Err(_) => return Err((ReasonCode::DeadlineExceeded, Some(allocation))),
                Ok(Err(error)) => return Err((error.reason_code(), Some(allocation))),
                Ok(Ok(outcome)) => outcome,
            };
        let Some(info) = outcome.package else {
            return Err((ReasonCode::AdapterError, Some(allocation)));
        };
        if self
            .allocations
            .mark_written_sized(allocation.id, allocation.state_version, info.bytes)
            .await
            .is_err()
        {
            return Err((ReasonCode::PersistenceError, Some(allocation)));
        }
        allocation.state_version += 1;
        let package_id = self
            .index_package(
                packages,
                PackageKind::RecoveryPoint,
                job,
                &allocation,
                &info,
            )
            .await
            .map_err(|()| (ReasonCode::PersistenceError, Some(allocation.clone())))?;
        Ok((allocation, (package_id, info.sha256)))
    }

    /// `db_apply`, `storage_apply`, `verify`, each under its own budget. `Err(())`: the job is not
    /// ours any more. The components record the failing step.
    async fn apply(
        &self,
        job: &JobRow,
        restore: &dyn RestoreAdapter,
        work: &RestoreWork,
        components: &mut Components,
    ) -> Result<Applied, ()> {
        let budget = self.config.deadline;
        // The recovery point is recorded on the job before the first target write.
        if !self
            .step(job, JobStep::DbApply, Some(components.clone()))
            .await
        {
            return Err(());
        }
        if bounded(budget, restore.apply_db(work)).await.is_err() {
            set(
                components,
                ComponentName::Database,
                ComponentOutcome::Failed,
                "RESTORE_FAILED",
            );
            return Ok(Applied::Failed("RESTORE_FAILED"));
        }
        set_ok(
            components,
            ComponentName::Database,
            ComponentOutcome::Restored,
        );
        set_ok(components, ComponentName::Auth, ComponentOutcome::Restored);
        if !self.step(job, JobStep::StorageApply, None).await {
            return Err(());
        }
        if bounded(budget, restore.apply_storage(work)).await.is_err() {
            set(
                components,
                ComponentName::Storage,
                ComponentOutcome::Failed,
                "RESTORE_FAILED",
            );
            return Ok(Applied::Failed("RESTORE_FAILED"));
        }
        set_ok(
            components,
            ComponentName::Storage,
            ComponentOutcome::Restored,
        );
        if !self.step(job, JobStep::Verify, None).await {
            return Err(());
        }
        if bounded(budget, restore.verify(work)).await.is_err() {
            set(
                components,
                ComponentName::Database,
                ComponentOutcome::Failed,
                "VERIFY_FAILED",
            );
            return Ok(Applied::Failed("VERIFY_FAILED"));
        }
        Ok(Applied::Done)
    }

    /// Apply the recovery point to the target. `failed` (`ROLLED_BACK`) when it holds, otherwise
    /// `recovery-required` (`ROLLBACK_FAILED`).
    #[allow(clippy::too_many_arguments)]
    async fn rollback(
        &self,
        job: JobRow,
        restore: &dyn RestoreAdapter,
        recovery_key: &StorageKey,
        recovery_sha256: &str,
        recovery_alloc: Allocation,
        mut components: Components,
        cause: &'static str,
    ) -> RunOutcome {
        let id = job.id;
        // Rollback gets its own budget (R9): a slow apply must not starve it.
        if !self
            .step(&job, JobStep::Rollback, Some(components.clone()))
            .await
        {
            return RunOutcome::Lost { job_id: id };
        }
        let work = RestoreWork {
            id: Uuid::new_v4(),
            target_instance: job.instance_id.clone(),
        };
        let budget = self.config.deadline;
        let held = async {
            restore.open(&work, recovery_key, recovery_sha256).await?;
            restore.apply_db(&work).await?;
            restore.apply_storage(&work).await?;
            restore.verify(&work).await
        };
        let result = bounded(budget, held).await;
        restore.close(&work).await;
        let recovery_package_id = components.recovery_point_id().map(str::to_owned);
        let package_uuid = recovery_package_id
            .as_deref()
            .and_then(|s| Uuid::parse_str(s).ok());
        let _ = cause; // the failing component already carries it
        match result {
            Ok(()) => {
                set_ok(
                    &mut components,
                    ComponentName::RecoveryPoint,
                    ComponentOutcome::Restored,
                );
                self.audit(
                    &job,
                    AuditEventKind::RollbackApplied,
                    AuditOutcome::Success,
                    Some(ReasonCode::RolledBack.as_str()),
                    package_uuid,
                )
                .await;
                let outcome = self
                    .transition_retry_with(
                        &job,
                        BackupJobStatus::Failed,
                        Some(ReasonCode::RolledBack),
                        Some(components),
                        None,
                        Some(JobStep::Rollback),
                    )
                    .await;
                match outcome {
                    Ok(TransitionResult::Applied) => {
                        // The target matches the recovery point again: nothing to keep.
                        self.release(&recovery_alloc).await;
                        RunOutcome::Failed {
                            job_id: id,
                            reason: ReasonCode::RolledBack,
                        }
                    }
                    Ok(TransitionResult::Lost) => RunOutcome::Lost { job_id: id },
                    Err(_) => RunOutcome::Stalled { job_id: id },
                }
            }
            Err(_) => {
                set(
                    &mut components,
                    ComponentName::RecoveryPoint,
                    ComponentOutcome::Failed,
                    "ROLLBACK_FAILED",
                );
                self.audit(
                    &job,
                    AuditEventKind::RollbackFailed,
                    AuditOutcome::Failure,
                    Some(ReasonCode::RollbackFailed.as_str()),
                    package_uuid,
                )
                .await;
                // The recovery allocation stays: the job is `recovery-required`, not `failed`.
                match self
                    .transition_retry_with(
                        &job,
                        BackupJobStatus::RecoveryRequired,
                        Some(ReasonCode::RollbackFailed),
                        Some(components),
                        None,
                        Some(JobStep::Rollback),
                    )
                    .await
                {
                    Ok(TransitionResult::Applied) => RunOutcome::RecoveryRequired { job_id: id },
                    Ok(TransitionResult::Lost) => RunOutcome::Lost { job_id: id },
                    Err(_) => RunOutcome::Stalled { job_id: id },
                }
            }
        }
    }

    /// One audit row for a recovery point or rollback event. Failure is ignored: the job state is
    /// what matters, and these rows are written after the fact.
    async fn audit(
        &self,
        job: &JobRow,
        event: AuditEventKind,
        outcome: AuditOutcome,
        reason: Option<&str>,
        package_id: Option<Uuid>,
    ) {
        let Some(audit) = &self.audit else { return };
        let _ = audit
            .record(
                None,
                AuditEvent {
                    occurred_at: self.clock.now(),
                    actor_sub: None,
                    instance_id: job.instance_id.clone(),
                    job_id: Some(job.id),
                    source_instance_id: None,
                    package_id,
                    allocation_id: None,
                    operation: "restore".to_owned(),
                    event,
                    outcome,
                    reason_code: reason.map(str::to_owned),
                    digest: None,
                    correlation_id: job.correlation_id.clone(),
                },
            )
            .await;
    }
}

fn upsert(components: &mut Components, state: ComponentState) {
    match components.0.iter_mut().find(|c| c.name == state.name) {
        Some(existing) => {
            *existing = ComponentState {
                package_id: existing.package_id.clone(),
                ..state
            }
        }
        None => components.0.push(state),
    }
}

fn set(components: &mut Components, name: ComponentName, state: ComponentOutcome, reason: &str) {
    upsert(components, ComponentState::new(name, state, Some(reason)));
}

fn set_ok(components: &mut Components, name: ComponentName, state: ComponentOutcome) {
    upsert(components, ComponentState::new(name, state, None));
}
