//! `JobStore` port (FN-15, FN-16; IFC section 9). WU-03 delivers `accept`, `get`,
//! `transition` and `claim_next`. `list` (WU-08) and `fence_older_epochs`
//! (WU-06) join the trait in the unit that first needs them.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thiserror::Error;
use uuid::Uuid;

use crate::domain::status::BackupJobStatus;

/// Job-level stable reason codes (IFC section 10.1, "Job-level reason codes").
/// Closed set: free text can never reach the `reason_code` column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReasonCode {
    RequiredComponentsUnavailable,
    AdapterError,
    DeadlineExceeded,
    AllocationLimit,
    PersistenceError,
    InterruptedRestart,
    DispatchFailed,
    AbandonedQueued,
    InstanceNotAllowed,
    PreflightRequired,
    RollbackFailed,
    RestoreFailed,
    RolledBack,
    VerifyFailed,
    InterruptedAfterTargetChange,
    PackageExpired,
    ChecksumMismatch,
    StorageUnavailable,
}

impl ReasonCode {
    pub const ALL: [ReasonCode; 18] = [
        ReasonCode::RequiredComponentsUnavailable,
        ReasonCode::AdapterError,
        ReasonCode::DeadlineExceeded,
        ReasonCode::AllocationLimit,
        ReasonCode::PersistenceError,
        ReasonCode::InterruptedRestart,
        ReasonCode::DispatchFailed,
        ReasonCode::AbandonedQueued,
        ReasonCode::InstanceNotAllowed,
        ReasonCode::PreflightRequired,
        ReasonCode::RollbackFailed,
        ReasonCode::RestoreFailed,
        ReasonCode::RolledBack,
        ReasonCode::VerifyFailed,
        ReasonCode::InterruptedAfterTargetChange,
        ReasonCode::PackageExpired,
        ReasonCode::ChecksumMismatch,
        ReasonCode::StorageUnavailable,
    ];

    /// Stored spelling, for example `ADAPTER_ERROR`.
    pub fn as_str(self) -> &'static str {
        match self {
            ReasonCode::RequiredComponentsUnavailable => "REQUIRED_COMPONENTS_UNAVAILABLE",
            ReasonCode::AdapterError => "ADAPTER_ERROR",
            ReasonCode::DeadlineExceeded => "DEADLINE_EXCEEDED",
            ReasonCode::AllocationLimit => "ALLOCATION_LIMIT",
            ReasonCode::PersistenceError => "PERSISTENCE_ERROR",
            ReasonCode::InterruptedRestart => "INTERRUPTED_RESTART",
            ReasonCode::DispatchFailed => "DISPATCH_FAILED",
            ReasonCode::AbandonedQueued => "ABANDONED_QUEUED",
            ReasonCode::InstanceNotAllowed => "INSTANCE_NOT_ALLOWED",
            ReasonCode::PreflightRequired => "PREFLIGHT_REQUIRED",
            ReasonCode::RollbackFailed => "ROLLBACK_FAILED",
            ReasonCode::RestoreFailed => "RESTORE_FAILED",
            ReasonCode::RolledBack => "ROLLED_BACK",
            ReasonCode::VerifyFailed => "VERIFY_FAILED",
            ReasonCode::InterruptedAfterTargetChange => "INTERRUPTED_AFTER_TARGET_CHANGE",
            ReasonCode::PackageExpired => "PACKAGE_EXPIRED",
            ReasonCode::ChecksumMismatch => "CHECKSUM_MISMATCH",
            ReasonCode::StorageUnavailable => "STORAGE_UNAVAILABLE",
        }
    }
}

/// Component name (IFC section 2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentName {
    Database,
    Auth,
    Storage,
    /// The restore job's pre-restore snapshot; `package_id` names it.
    RecoveryPoint,
}

/// Component state (IFC section 2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentOutcome {
    SyntheticCaptured,
    Unavailable,
    Captured,
    /// Captured with some objects flagged (changed or deleted during capture): a warning.
    Flagged,
    Restored,
    Failed,
}

/// One entry of the `components` jsonb array: `{name, state, reason_code}`
/// (IFC section 2.3). Reason codes are the component codes
/// `DB_SYNTHETIC_ONLY`, `AUTH_NOT_CAPTURED`, `STORAGE_NOT_CAPTURED`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentState {
    pub name: ComponentName,
    pub state: ComponentOutcome,
    pub reason_code: Option<String>,
    /// The recovery-point package id (`recovery_point` component only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_id: Option<String>,
    /// Flagged object count (`storage` component in state `flagged`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
}

impl ComponentState {
    pub fn new(name: ComponentName, state: ComponentOutcome, reason: Option<&str>) -> Self {
        Self {
            name,
            state,
            reason_code: reason.map(str::to_owned),
            package_id: None,
            count: None,
        }
    }
}

impl Components {
    /// Number of flagged objects across components (the job `warnings`).
    pub fn warnings(&self) -> u32 {
        self.0.iter().filter_map(|c| c.count).sum()
    }

    pub fn recovery_point_id(&self) -> Option<&str> {
        self.0
            .iter()
            .find(|c| c.name == ComponentName::RecoveryPoint)
            .and_then(|c| c.package_id.as_deref())
    }
}

/// Stored as the `components` jsonb array.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Components(pub Vec<ComponentState>);

/// A job to insert. There is deliberately no status field: the store only ever
/// inserts `queued` (WU-02 known limitation: the store inserts only queued).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewJob {
    pub id: Uuid,
    pub actor_sub: String,
    pub instance_id: String,
    /// `backup` or `restore` (the legacy `backup_db_slice` is no longer created).
    pub operation: String,
    /// A restore job's input package.
    pub package_id: Option<Uuid>,
    pub correlation_id: String,
    pub epoch: i64,
    pub created_at: DateTime<Utc>,
    pub retain_until: DateTime<Utc>,
}

/// Idempotency scope row inserted with the job. Digests only, never the raw key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdemRecord {
    pub id: Uuid,
    pub actor_sub: String,
    pub operation: String,
    pub key_digest: String,
    pub request_fingerprint: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobCursor {
    pub created_at: DateTime<Utc>,
    pub id: Uuid,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobRow {
    pub id: Uuid,
    pub actor_sub: String,
    pub instance_id: String,
    /// `backup_db_slice` (legacy rows), `backup` or `restore`.
    pub operation: String,
    /// True only for legacy `backup_db_slice` rows.
    pub synthetic: bool,
    pub status: BackupJobStatus,
    pub state_version: i64,
    pub reason_code: Option<String>,
    pub components: Components,
    /// Current step while `running`, the failing step once `failed`.
    pub step: Option<String>,
    /// A backup job's output package; a restore job's input package. No FK (G2).
    pub package_id: Option<Uuid>,
    pub epoch: i64,
    pub correlation_id: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub deadline_at: Option<DateTime<Utc>>,
    pub retain_until: DateTime<Utc>,
}

impl JobRow {
    /// A restore past its recovery point may already have changed the target: a crash or a
    /// deadline there must end in `recovery-required`, never a plain `failed` (R9, G4).
    pub fn target_touched(&self) -> bool {
        self.operation == "restore"
            && self.step.as_deref().is_some_and(|step| {
                matches!(step, "db_apply" | "storage_apply" | "verify" | "rollback")
            })
    }
}

/// A stored idempotency row found for a key digest (FN-08). Digests only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdemMatch {
    pub job_id: Uuid,
    pub request_fingerprint: String,
}

/// `Replayed` is decided by the handler through [`JobStore::find_idempotency`] (WU-07),
/// not by `accept`.
#[derive(Debug, Clone, PartialEq)]
pub enum AcceptResult {
    Created(JobRow),
}

/// `Lost`: another actor won the compare-and-set; the caller must not replay effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionResult {
    Applied,
    Lost,
}

/// Display strings are fixed and carry no database detail.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum StoreError {
    /// A unique violation on insert: the partial unique index (one queued or running
    /// job per instance) or the idempotency UNIQUE `(actor_sub, operation, key_digest)`.
    /// IFC section 4: on ANY unique violation the caller rolls back and re-reads
    /// `backup_idempotency` by `key_digest` to choose replay, `IDEMPOTENCY_KEY_REUSED`
    /// or `CONCURRENCY_LIMIT`. A primary-key clash is `Persistence`.
    #[error("another job is already queued or running for this instance")]
    ConcurrencyConflict,
    #[error("job not found")]
    NotFound,
    /// The edge is outside queued->running, queued->failed, running->incomplete,
    /// running->failed (includes every move out of a terminal state).
    #[error("transition not allowed")]
    IllegalTransition {
        from: BackupJobStatus,
        to: BackupJobStatus,
    },
    /// The audit write was rejected on a healthy connection, so the sensitive
    /// operation was refused and rolled back (IFC 6.3; FD 6.6 `AuditError::Rejected`).
    #[error("audit unavailable")]
    AuditUnavailable,
    /// Outage: connection loss, pool exhaustion or statement timeout, from the store's
    /// own statements or from the audit sink (`AuditError::Unavailable`). Maps to 503
    /// `STORE_UNAVAILABLE` (FD 6.6).
    #[error("store unavailable")]
    StoreUnavailable,
    /// Carries no database text, so no SQL or driver detail can leak through `Debug`.
    #[error("store persistence error")]
    Persistence,
}

/// The step a job is in (R5), shown to operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobStep {
    Capture,
    Package,
    RecoveryPoint,
    DbApply,
    StorageApply,
    Verify,
    Rollback,
}

impl JobStep {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStep::Capture => "capture",
            JobStep::Package => "package",
            JobStep::RecoveryPoint => "recovery_point",
            JobStep::DbApply => "db_apply",
            JobStep::StorageApply => "storage_apply",
            JobStep::Verify => "verify",
            JobStep::Rollback => "rollback",
        }
    }
}

#[async_trait]
pub trait JobStore: Send + Sync {
    /// Insert a `queued` job and its idempotency row on the caller's transaction.
    async fn accept(
        &self,
        tx: &DatabaseTransaction,
        new: NewJob,
        idem: IdemRecord,
    ) -> Result<AcceptResult, StoreError>;

    async fn get(&self, id: Uuid) -> Result<Option<JobRow>, StoreError>;

    /// Read the jobs of the given instances in stable newest-first order (IF-03).
    async fn list(
        &self,
        _instances: &[String],
        _limit: u32,
        _before: Option<JobCursor>,
    ) -> Result<Vec<JobRow>, StoreError> {
        Ok(Vec::new())
    }

    /// The unexpired idempotency row for `(actor_sub, operation, key_digest)`, if any
    /// (`expires_at > now`). A row past `expires_at` that the sweeper has not purged yet
    /// counts as absent (IFC section 4, expiry semantics).
    async fn find_idempotency(
        &self,
        _actor_sub: &str,
        _operation: &str,
        _key_digest: &str,
        _now: DateTime<Utc>,
    ) -> Result<Option<IdemMatch>, StoreError> {
        Ok(None)
    }

    /// Delete the expired, unpurged idempotency row for the scope on the caller's
    /// acceptance transaction, so the UNIQUE index cannot block a new request. The old
    /// job row remains until its own retention purge.
    async fn delete_expired_idempotency(
        &self,
        _tx: &DatabaseTransaction,
        _actor_sub: &str,
        _operation: &str,
        _key_digest: &str,
        _now: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        Ok(())
    }

    /// Compare-and-set on `(status, state_version)`. Writes the matching `job.*`
    /// audit row in the same transaction; an audit failure refuses the transition.
    async fn transition(
        &self,
        id: Uuid,
        expect: (BackupJobStatus, i64),
        to: BackupJobStatus,
        reason: Option<ReasonCode>,
        comps: Option<Components>,
    ) -> Result<TransitionResult, StoreError>;

    /// Same compare-and-set as `transition`, also recording the job's `package_id` and
    /// `step` in the same statement (terminal rows are immutable afterwards). The default
    /// is for stores that do not track them.
    #[allow(clippy::too_many_arguments)]
    async fn finish(
        &self,
        id: Uuid,
        expect: (BackupJobStatus, i64),
        to: BackupJobStatus,
        reason: Option<ReasonCode>,
        comps: Option<Components>,
        _package_id: Option<Uuid>,
        _step: Option<JobStep>,
    ) -> Result<TransitionResult, StoreError> {
        self.transition(id, expect, to, reason, comps).await
    }

    /// Set the current step of a `running` job. `state_version` is NOT bumped, so the
    /// worker's compare-and-set handle stays valid, and `deadline_at` is refreshed to
    /// `now + deadline` (a per-step budget, G4). `components`, when given, replaces the stored
    /// array (a restore records its recovery point before the target is touched, so a crash
    /// still shows it). `Lost` when the job is no longer `running`.
    async fn set_step(
        &self,
        _id: Uuid,
        _expect_version: i64,
        _step: JobStep,
        _deadline: Duration,
        _components: Option<Components>,
    ) -> Result<TransitionResult, StoreError> {
        Ok(TransitionResult::Applied)
    }

    /// Conditional claim of the oldest `queued` job to `running`: sets `epoch`,
    /// `started_at` and `deadline_at = now + deadline`, bumps `state_version`, and
    /// writes `job.running` in the same transaction. `None` when nothing was claimed.
    async fn claim_next(
        &self,
        epoch: i64,
        deadline: Duration,
    ) -> Result<Option<JobRow>, StoreError>;

    /// Atomically create or increment the durable lifecycle epoch.
    async fn advance_epoch(&self, _now: DateTime<Utc>) -> Result<i64, StoreError> {
        Ok(0)
    }

    /// Complete, unfiltered job inventory for reconciliation.
    async fn list_for_reconciliation(&self) -> Result<Vec<JobRow>, StoreError> {
        Ok(Vec::new())
    }

    /// CAS fence. The status, epoch and state version must all still match; an applied
    /// transition and `reconcile.fenced` audit entry commit in one transaction.
    #[allow(clippy::too_many_arguments)]
    async fn fence_job(
        &self,
        _id: Uuid,
        _expected_epoch: i64,
        _expected_status: BackupJobStatus,
        _expected_state_version: i64,
        _target_status: BackupJobStatus,
        _reason: ReasonCode,
        _now: DateTime<Utc>,
    ) -> Result<TransitionResult, StoreError> {
        Ok(TransitionResult::Lost)
    }

    /// Complete set of jobs whose deadline is at or before `now` in `epoch`.
    async fn list_deadline_expired(
        &self,
        _now: DateTime<Utc>,
        _epoch: i64,
    ) -> Result<Vec<JobRow>, StoreError> {
        Ok(Vec::new())
    }
}
