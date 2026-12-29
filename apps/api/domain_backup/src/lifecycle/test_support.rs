//! In-memory doubles and fixtures for the WU-05 worker tests. Test-only. `FakeClock` is
//! defined here because `domain::clock` ships only `SystemClock` (IFC section 9:
//! fault-injecting wrappers and `FakeClock` live behind `#[cfg(test)]`).

use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, TimeZone, Utc};
use sea_orm::DatabaseTransaction;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::domain::clock::Clock;
use crate::domain::state_machine::is_allowed;
use crate::domain::status::{BackupJobStatus, JobKind};
use crate::ports::allocation_store::{
    Allocation, AllocationError, AllocationRecoveryRow, AllocationState, AllocationStore,
    AllocationTotals, BudgetKind, CleanupFailureOutcome,
};
use crate::ports::audit::{AuditEvent, AuditSink};
use crate::ports::capture::{CaptureAdapter, CaptureContext, CaptureError, CaptureOutcome};
use crate::ports::fixture_storage::{
    DeleteOutcome, FixtureStorage, InventoryPage, StorageError, StorageKey,
};
use crate::ports::job_store::{
    AcceptResult, ComponentName, ComponentOutcome, ComponentState, Components, IdemRecord, JobRow,
    JobStep, JobStore, NewJob, ReasonCode, StoreError, TransitionResult,
};
use crate::ports::package_store::{NewPackage, PackageStore};
use crate::ports::policy::{ClaimPolicy, PolicyDecision, PolicyError};

pub(crate) const INSTANCE: &str = "local-1";

pub(crate) fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 22, 12, 0, 0).unwrap()
}

/// Shared ordered event log: each double appends one line per call.
pub(crate) type Log = Arc<Mutex<Vec<String>>>;

pub(crate) fn new_log() -> Log {
    Arc::default()
}

pub(crate) fn log_lines(log: &Log) -> Vec<String> {
    log.lock().unwrap().clone()
}

fn push(log: &Log, line: impl Into<String>) {
    log.lock().unwrap().push(line.into());
}

#[derive(Debug)]
pub(crate) struct FakeClock(Mutex<DateTime<Utc>>);

impl FakeClock {
    pub fn new(at: DateTime<Utc>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(at)))
    }
    pub fn advance(&self, by: Duration) {
        let mut g = self.0.lock().unwrap();
        *g += ChronoDuration::from_std(by).unwrap();
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

/// Advance the fake wall clock and tokio's paused time together (`advance_both`, TS-68).
pub(crate) async fn advance_both(clock: &FakeClock, by: Duration) {
    clock.advance(by);
    tokio::time::advance(by).await;
}

/// The exact components array of the contract (IFC section 2.3, TS-47).
pub(crate) fn contract_components() -> Components {
    Components(vec![
        ComponentState::new(
            ComponentName::Database,
            ComponentOutcome::SyntheticCaptured,
            Some("DB_SYNTHETIC_ONLY"),
        ),
        ComponentState::new(
            ComponentName::Auth,
            ComponentOutcome::Unavailable,
            Some("AUTH_NOT_CAPTURED"),
        ),
        ComponentState::new(
            ComponentName::Storage,
            ComponentOutcome::Unavailable,
            Some("STORAGE_NOT_CAPTURED"),
        ),
    ])
}

pub(crate) fn ctx() -> CaptureContext {
    CaptureContext {
        job_id: Uuid::new_v4(),
        instance_id: INSTANCE.to_owned(),
        correlation_id: "corr-test".to_owned(),
        storage_key: StorageKey::from_allocation_id(Uuid::new_v4()),
    }
}

// ---------------------------------------------------------------- job store double

/// One `transition` call as the double saw it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TransitionCall {
    pub id: Uuid,
    pub to: BackupJobStatus,
    pub reason: Option<ReasonCode>,
    /// `Ok(true)` applied, `Ok(false)` lost, `Err` an injected or guard failure.
    pub result: Result<bool, StoreError>,
}

/// In-memory `JobStore` with the same compare-and-set and guard semantics as
/// `DbJobStore`. Injected failures apply to transitions other than `-> running`.
pub(crate) struct MemJobStore {
    clock: Arc<dyn Clock>,
    log: Log,
    state: Mutex<MemJobs>,
    /// When set, every `claim_next` waits here before it looks at the queue, so that
    /// concurrent claimers are all in flight together (explicit contention, no sleeps).
    claim_gate: Mutex<Option<Arc<tokio::sync::Barrier>>>,
}

#[derive(Default)]
struct MemJobs {
    rows: HashMap<Uuid, JobRow>,
    calls: Vec<TransitionCall>,
    terminal_failures: VecDeque<StoreError>,
    terminal_attempt_times: Vec<tokio::time::Instant>,
    /// `set_step` calls in order: the steps a job went through.
    steps: Vec<JobStep>,
    /// Steps at which `set_step` reports `Lost` (the job is no longer ours).
    lose_at: Option<JobStep>,
}

impl std::fmt::Debug for MemJobStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemJobStore").finish_non_exhaustive()
    }
}

impl MemJobStore {
    pub fn new(clock: Arc<dyn Clock>, log: Log) -> Arc<Self> {
        Arc::new(Self {
            clock,
            log,
            state: Mutex::default(),
            claim_gate: Mutex::default(),
        })
    }

    /// `set_step` reports `Lost` for `step` (the job was taken over).
    pub fn lose_at(&self, step: JobStep) {
        self.state.lock().unwrap().lose_at = Some(step);
    }

    /// Make `parties` concurrent `claim_next` calls meet before any of them claims.
    pub fn gate_claims(&self, parties: usize) {
        *self.claim_gate.lock().unwrap() = Some(Arc::new(tokio::sync::Barrier::new(parties)));
    }

    /// Steps `set_step` was called with, in order.
    pub fn steps(&self) -> Vec<JobStep> {
        self.state.lock().unwrap().steps.clone()
    }

    /// Queue a job of `operation` (`backup`, `restore`) with an optional input package.
    pub fn seed_operation(&self, instance: &str, operation: &str, package: Option<Uuid>) -> Uuid {
        let id = self.seed_queued(instance);
        let mut s = self.state.lock().unwrap();
        let row = s.rows.get_mut(&id).expect("seeded");
        row.operation = operation.to_owned();
        row.synthetic = operation == "backup_db_slice";
        row.package_id = package;
        id
    }

    /// A `succeeded` backup of `instance` whose package is `package`.
    pub fn seed_succeeded_backup(&self, instance: &str, package: Option<Uuid>) -> Uuid {
        let id = self.seed_operation(instance, "backup", package);
        let mut s = self.state.lock().unwrap();
        let row = s.rows.get_mut(&id).expect("seeded");
        row.status = BackupJobStatus::Succeeded;
        row.finished_at = Some(row.created_at);
        id
    }

    pub fn seed_queued(&self, instance: &str) -> Uuid {
        let id = Uuid::new_v4();
        let now = self.clock.now();
        let row = JobRow {
            id,
            actor_sub: "admin-sub-1".to_owned(),
            instance_id: instance.to_owned(),
            operation: "backup_db_slice".to_owned(),
            step: None,
            package_id: None,
            synthetic: true,
            status: BackupJobStatus::Queued,
            state_version: 0,
            reason_code: None,
            components: Components::default(),
            epoch: 1,
            correlation_id: format!("corr-{id}"),
            created_at: now,
            updated_at: now,
            started_at: None,
            finished_at: None,
            deadline_at: None,
            retain_until: now + ChronoDuration::days(30),
        };
        self.state.lock().unwrap().rows.insert(id, row);
        id
    }

    pub fn row(&self, id: Uuid) -> JobRow {
        self.state.lock().unwrap().rows[&id].clone()
    }

    pub fn calls(&self) -> Vec<TransitionCall> {
        self.state.lock().unwrap().calls.clone()
    }

    /// The next terminal transitions fail with these errors, in order.
    pub fn inject_terminal_failures(&self, errs: Vec<StoreError>) {
        self.state.lock().unwrap().terminal_failures = errs.into();
    }

    /// Paused-clock instants of every attempted terminal transition.
    pub fn terminal_attempt_times(&self) -> Vec<tokio::time::Instant> {
        self.state.lock().unwrap().terminal_attempt_times.clone()
    }

    /// What the sweeper does to a job past its deadline (FD 6.4, 6.7 step 1): it reads only
    /// the Clock, and refuses (test failure) to fail a job that is not yet due.
    pub async fn sweep_deadline(&self, id: Uuid) -> TransitionResult {
        let snapshot = self.row(id);
        self.sweep_from(&snapshot).await
    }

    /// The same sweep, acting on a snapshot taken earlier (a sweeper that read the job
    /// before another actor finished it), so a lost compare-and-set can be exercised.
    pub async fn sweep_from(&self, snapshot: &JobRow) -> TransitionResult {
        let due = snapshot
            .deadline_at
            .expect("the sweeper only sees claimed jobs");
        assert!(
            self.clock.now() >= due,
            "the sweeper must not fail a job before its deadline"
        );
        self.transition(
            snapshot.id,
            (snapshot.status, snapshot.state_version),
            BackupJobStatus::Failed,
            Some(ReasonCode::DeadlineExceeded),
            None,
        )
        .await
        .expect("sweeper transition")
    }
}

#[async_trait]
impl JobStore for MemJobStore {
    async fn accept(
        &self,
        _tx: &DatabaseTransaction,
        _new: NewJob,
        _idem: IdemRecord,
    ) -> Result<AcceptResult, StoreError> {
        Err(StoreError::Persistence)
    }

    async fn get(&self, id: Uuid) -> Result<Option<JobRow>, StoreError> {
        Ok(self.state.lock().unwrap().rows.get(&id).cloned())
    }

    async fn transition(
        &self,
        id: Uuid,
        expect: (BackupJobStatus, i64),
        to: BackupJobStatus,
        reason: Option<ReasonCode>,
        comps: Option<Components>,
    ) -> Result<TransitionResult, StoreError> {
        push(&self.log, format!("transition:{}", wire(to)));
        let mut s = self.state.lock().unwrap();
        let record = |s: &mut MemJobs, result: Result<bool, StoreError>| {
            s.calls.push(TransitionCall {
                id,
                to,
                reason,
                result,
            });
        };
        let terminal = to != BackupJobStatus::Running;
        if terminal {
            s.terminal_attempt_times.push(tokio::time::Instant::now());
            if let Some(e) = s.terminal_failures.pop_front() {
                record(&mut s, Err(clone_err(&e)));
                return Err(e);
            }
        }
        let (from, version) = expect;
        let kind = s
            .rows
            .get(&id)
            .and_then(|r| JobKind::from_operation(&r.operation))
            .unwrap_or(JobKind::BackupDbSlice);
        if !is_allowed(kind, from, to) {
            record(&mut s, Err(StoreError::IllegalTransition { from, to }));
            return Err(StoreError::IllegalTransition { from, to });
        }
        let now = self.clock.now();
        let Some(row) = s.rows.get_mut(&id) else {
            record(&mut s, Err(StoreError::NotFound));
            return Err(StoreError::NotFound);
        };
        if row.status != from || row.state_version != version {
            record(&mut s, Ok(false));
            return Ok(TransitionResult::Lost);
        }
        row.status = to;
        row.state_version += 1;
        row.updated_at = now;
        if reason.is_some() {
            row.reason_code = reason.map(|r| r.as_str().to_owned());
        }
        if let Some(c) = comps {
            row.components = c;
        }
        if !matches!(to, BackupJobStatus::Queued | BackupJobStatus::Running) {
            row.finished_at = Some(now);
        }
        record(&mut s, Ok(true));
        Ok(TransitionResult::Applied)
    }

    async fn finish(
        &self,
        id: Uuid,
        expect: (BackupJobStatus, i64),
        to: BackupJobStatus,
        reason: Option<ReasonCode>,
        comps: Option<Components>,
        package_id: Option<Uuid>,
        step: Option<JobStep>,
    ) -> Result<TransitionResult, StoreError> {
        let result = self.transition(id, expect, to, reason, comps).await?;
        if result == TransitionResult::Applied {
            let mut s = self.state.lock().unwrap();
            if let Some(row) = s.rows.get_mut(&id) {
                row.package_id = package_id.or(row.package_id);
                row.step = step.map(|s| s.as_str().to_owned()).or(row.step.take());
            }
        }
        Ok(result)
    }

    async fn set_step(
        &self,
        id: Uuid,
        expect_version: i64,
        step: JobStep,
        deadline: Duration,
        components: Option<Components>,
    ) -> Result<TransitionResult, StoreError> {
        let now = self.clock.now();
        let mut s = self.state.lock().unwrap();
        if s.lose_at == Some(step) {
            return Ok(TransitionResult::Lost);
        }
        s.steps.push(step);
        let Some(row) = s.rows.get_mut(&id) else {
            return Err(StoreError::NotFound);
        };
        if row.status != BackupJobStatus::Running || row.state_version != expect_version {
            return Ok(TransitionResult::Lost);
        }
        row.step = Some(step.as_str().to_owned());
        row.deadline_at = Some(now + ChronoDuration::from_std(deadline).unwrap());
        if let Some(c) = components {
            row.components = c;
        }
        Ok(TransitionResult::Applied)
    }

    async fn claim_next(
        &self,
        epoch: i64,
        deadline: Duration,
    ) -> Result<Option<JobRow>, StoreError> {
        let gate = self.claim_gate.lock().unwrap().clone();
        if let Some(gate) = gate {
            gate.wait().await;
        }
        let now = self.clock.now();
        let mut s = self.state.lock().unwrap();
        let next = s
            .rows
            .values()
            .filter(|r| r.status == BackupJobStatus::Queued)
            .min_by_key(|r| (r.created_at, r.id))
            .map(|r| r.id);
        let Some(id) = next else {
            return Ok(None);
        };
        push(&self.log, "claim");
        let row = s.rows.get_mut(&id).expect("row");
        row.status = BackupJobStatus::Running;
        row.state_version += 1;
        row.epoch = epoch;
        row.started_at = Some(now);
        row.deadline_at = Some(now + ChronoDuration::from_std(deadline).unwrap());
        row.updated_at = now;
        Ok(Some(row.clone()))
    }
}

impl Clone for TransitionCall {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            to: self.to,
            reason: self.reason,
            result: match &self.result {
                Ok(b) => Ok(*b),
                Err(e) => Err(clone_err(e)),
            },
        }
    }
}

fn clone_err(e: &StoreError) -> StoreError {
    match e {
        StoreError::ConcurrencyConflict => StoreError::ConcurrencyConflict,
        StoreError::NotFound => StoreError::NotFound,
        StoreError::IllegalTransition { from, to } => StoreError::IllegalTransition {
            from: *from,
            to: *to,
        },
        StoreError::AuditUnavailable => StoreError::AuditUnavailable,
        StoreError::StoreUnavailable => StoreError::StoreUnavailable,
        StoreError::Persistence => StoreError::Persistence,
    }
}

fn wire(s: BackupJobStatus) -> &'static str {
    match s {
        BackupJobStatus::Queued => "queued",
        BackupJobStatus::Running => "running",
        BackupJobStatus::Succeeded => "succeeded",
        BackupJobStatus::Failed => "failed",
        BackupJobStatus::RecoveryRequired => "recovery-required",
        BackupJobStatus::Incomplete => "incomplete",
    }
}

// ---------------------------------------------------------------- allocation double

type UploadSinks = (Arc<MemPackageStore>, Arc<dyn AuditSink>);

/// In-memory `AllocationStore` with budget checks and version compare-and-set.
pub(crate) struct MemAllocStore {
    log: Log,
    alloc_max: u64,
    total_max: u64,
    rows: Mutex<HashMap<Uuid, Allocation>>,
    register_error: Mutex<Option<AllocationError>>,
    mark_written_error: Mutex<Option<AllocationError>>,
    register_delay: Mutex<Option<(Arc<FakeClock>, Duration)>>,
    uploads: Mutex<Option<UploadSinks>>,
}

impl std::fmt::Debug for MemAllocStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemAllocStore").finish_non_exhaustive()
    }
}

impl MemAllocStore {
    pub fn new(log: Log) -> Arc<Self> {
        Self::with_alloc_max(log, 256 * 1024 * 1024)
    }

    pub fn with_alloc_max(log: Log, alloc_max: u64) -> Arc<Self> {
        Self::with_limits(log, alloc_max, 1024 * 1024 * 1024)
    }

    /// CFG-12 / CFG-13 style limits (defaults 256 MiB per allocation, 1 GiB total).
    pub fn with_limits(log: Log, alloc_max: u64, total_max: u64) -> Arc<Self> {
        Arc::new(Self {
            log,
            alloc_max,
            total_max,
            rows: Mutex::default(),
            register_error: Mutex::default(),
            mark_written_error: Mutex::default(),
            register_delay: Mutex::default(),
            uploads: Mutex::default(),
        })
    }

    /// Where `mark_uploaded` writes the package and its audit row.
    pub fn with_uploads(
        self: Arc<Self>,
        packages: Arc<MemPackageStore>,
        audit: Arc<dyn AuditSink>,
    ) -> Arc<Self> {
        *self.uploads.lock().unwrap() = Some((packages, audit));
        self
    }

    /// Compare-and-set on `(state, version)`; returns the changed row.
    fn move_row(
        &self,
        id: Uuid,
        ver: i64,
        from: AllocationState,
        to: AllocationState,
    ) -> Option<Allocation> {
        let mut rows = self.rows.lock().unwrap();
        let row = rows
            .get_mut(&id)
            .filter(|row| row.state == from && row.state_version == ver)?;
        row.state = to;
        row.state_version += 1;
        Some(row.clone())
    }

    pub fn fail_register(&self, e: AllocationError) {
        *self.register_error.lock().unwrap() = Some(e);
    }

    pub fn fail_mark_written(&self, e: AllocationError) {
        *self.mark_written_error.lock().unwrap() = Some(e);
    }

    /// Advance wall and paused Tokio time during the next registration only.
    pub fn delay_next_register(&self, clock: Arc<FakeClock>, by: Duration) {
        *self.register_delay.lock().unwrap() = Some((clock, by));
    }

    pub fn all(&self) -> Vec<Allocation> {
        self.rows.lock().unwrap().values().cloned().collect()
    }

    /// Rows of the job that are still live (`registered` or `written`).
    pub fn live_for(&self, job: Uuid) -> Vec<Allocation> {
        self.all()
            .into_iter()
            .filter(|a| {
                a.job_id == Some(job)
                    && matches!(
                        a.state,
                        AllocationState::Registered | AllocationState::Written
                    )
            })
            .collect()
    }

    /// A live allocation of another owner that already holds `bytes` of the total budget.
    pub fn seed_live(&self, bytes: u64) {
        let id = Uuid::new_v4();
        self.rows.lock().unwrap().insert(
            id,
            Allocation {
                id,
                job_id: None,
                storage_key: StorageKey::from_allocation_id(id),
                state: AllocationState::Written,
                state_version: 1,
                epoch: 1,
                bytes_reserved: bytes,
                expires_at: t0() + ChronoDuration::hours(24),
                orphan_grace_until: None,
                cleanup_attempts: 0,
                next_attempt_at: None,
                last_reason_code: None,
                created_at: t0(),
                updated_at: t0(),
                deleted_at: None,
            },
        );
    }
}

#[async_trait]
impl AllocationStore for MemAllocStore {
    async fn register(
        &self,
        job: Option<Uuid>,
        bytes: u64,
        epoch: i64,
        expires: DateTime<Utc>,
    ) -> Result<Allocation, AllocationError> {
        push(&self.log, "register");
        let register_delay = { self.register_delay.lock().unwrap().take() };
        if let Some((clock, by)) = register_delay {
            advance_both(&clock, by).await;
            tokio::task::yield_now().await;
        }
        if let Some(e) = self.register_error.lock().unwrap().take() {
            return Err(e);
        }
        if bytes > self.alloc_max {
            return Err(AllocationError::BudgetExceeded(BudgetKind::PerAllocation));
        }
        let live: u64 = self
            .rows
            .lock()
            .unwrap()
            .values()
            .filter(|a| a.state != AllocationState::Deleted)
            .map(|a| a.bytes_reserved)
            .sum();
        if live.saturating_add(bytes) > self.total_max {
            return Err(AllocationError::BudgetExceeded(BudgetKind::Total));
        }
        let id = Uuid::new_v4();
        let row = Allocation {
            id,
            job_id: job,
            storage_key: StorageKey::from_allocation_id(id),
            state: AllocationState::Registered,
            state_version: 0,
            epoch,
            bytes_reserved: bytes,
            expires_at: expires,
            orphan_grace_until: None,
            cleanup_attempts: 0,
            next_attempt_at: None,
            last_reason_code: None,
            created_at: t0(),
            updated_at: t0(),
            deleted_at: None,
        };
        self.rows.lock().unwrap().insert(id, row.clone());
        Ok(row)
    }

    async fn mark_written(&self, id: Uuid, ver: i64) -> Result<(), AllocationError> {
        push(&self.log, "mark_written");
        if let Some(e) = self.mark_written_error.lock().unwrap().take() {
            return Err(e);
        }
        let mut rows = self.rows.lock().unwrap();
        let row = rows.get_mut(&id).ok_or(AllocationError::Lost)?;
        if row.state != AllocationState::Registered || row.state_version != ver {
            return Err(AllocationError::Lost);
        }
        row.state = AllocationState::Written;
        row.state_version += 1;
        Ok(())
    }

    async fn mark_uploaded(
        &self,
        id: Uuid,
        ver: i64,
        package: NewPackage,
        audit: AuditEvent,
    ) -> Result<(), AllocationError> {
        push(&self.log, "mark_uploaded");
        let uploads = self.uploads.lock().unwrap().clone();
        let (packages, sink) = uploads.ok_or(AllocationError::Persistence)?;
        let current = self.get(id).await?;
        if !current
            .is_some_and(|a| a.state == AllocationState::Registered && a.state_version == ver)
        {
            return Err(AllocationError::Lost);
        }
        if sink.record(None, audit).await.is_err() {
            return Err(AllocationError::AuditUnavailable);
        }
        let (bytes, expires_at) = (package.bytes, package.expires_at);
        packages
            .insert(package)
            .await
            .map_err(|_| AllocationError::Persistence)?;
        self.move_row(
            id,
            ver,
            AllocationState::Registered,
            AllocationState::Written,
        )
        .ok_or(AllocationError::Lost)?;
        let mut rows = self.rows.lock().unwrap();
        let row = rows.get_mut(&id).ok_or(AllocationError::Lost)?;
        row.bytes_reserved = row.bytes_reserved.min(bytes.max(1) as u64);
        row.expires_at = expires_at;
        Ok(())
    }

    async fn release(&self, id: Uuid, ver: i64) -> Result<(), AllocationError> {
        push(&self.log, "release");
        let mut rows = self.rows.lock().unwrap();
        let row = rows.get_mut(&id).ok_or(AllocationError::Lost)?;
        if !matches!(
            row.state,
            AllocationState::Registered | AllocationState::Written
        ) || row.state_version != ver
        {
            return Err(AllocationError::Lost);
        }
        row.state = AllocationState::ReleasePending;
        row.state_version += 1;
        Ok(())
    }

    async fn claim_for_delete(
        &self,
        id: Uuid,
        ver: i64,
    ) -> Result<Option<Allocation>, AllocationError> {
        Ok(self.move_row(
            id,
            ver,
            AllocationState::ReleasePending,
            AllocationState::Deleting,
        ))
    }
    async fn mark_deleted(&self, id: Uuid, ver: i64) -> Result<(), AllocationError> {
        self.move_row(id, ver, AllocationState::Deleting, AllocationState::Deleted)
            .map(|_| ())
            .ok_or(AllocationError::Lost)
    }
    async fn record_cleanup_failure(
        &self,
        _id: Uuid,
        _ver: i64,
        _reason: ReasonCode,
        _now: DateTime<Utc>,
    ) -> Result<CleanupFailureOutcome, AllocationError> {
        Err(AllocationError::Persistence)
    }
    async fn insert_orphan(
        &self,
        _id: Uuid,
        _key: &StorageKey,
        _bytes: u64,
        _now: DateTime<Utc>,
    ) -> Result<(), AllocationError> {
        Err(AllocationError::Persistence)
    }
    async fn due_for_cleanup(
        &self,
        _now: DateTime<Utc>,
    ) -> Result<Vec<Allocation>, AllocationError> {
        let mut due = self.all();
        due.retain(|a| a.state == AllocationState::ReleasePending);
        Ok(due)
    }
    async fn totals(&self) -> Result<AllocationTotals, AllocationError> {
        Err(AllocationError::Persistence)
    }
    async fn get(&self, id: Uuid) -> Result<Option<Allocation>, AllocationError> {
        Ok(self.rows.lock().unwrap().get(&id).cloned())
    }

    /// Rows without an owner job, as uploads are.
    async fn list_for_reconciliation(&self) -> Result<Vec<AllocationRecoveryRow>, AllocationError> {
        let packages = self.uploads.lock().unwrap().as_ref().map(|u| u.0.all());
        Ok(self
            .all()
            .into_iter()
            .map(|allocation| AllocationRecoveryRow {
                has_package: packages
                    .iter()
                    .flatten()
                    .any(|p| p.allocation_id == allocation.id),
                allocation,
                owner_status: None,
                owner_epoch: None,
            })
            .collect())
    }
    async fn reconcile_state(
        &self,
        id: Uuid,
        expected: (AllocationState, i64, i64),
        to: AllocationState,
        _now: DateTime<Utc>,
    ) -> Result<TransitionResult, AllocationError> {
        Ok(match self.move_row(id, expected.1, expected.0, to) {
            Some(_) => TransitionResult::Applied,
            None => TransitionResult::Lost,
        })
    }
}

// ---------------------------------------------------------------- storage double

pub(crate) struct MemStorage {
    log: Option<Log>,
    writes: Mutex<Vec<(StorageKey, Vec<u8>)>>,
    error: Option<StorageError>,
}

impl std::fmt::Debug for MemStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemStorage").finish_non_exhaustive()
    }
}

impl MemStorage {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            log: None,
            writes: Mutex::default(),
            error: None,
        })
    }
    pub fn logged(log: Log) -> Arc<Self> {
        Arc::new(Self {
            log: Some(log),
            writes: Mutex::default(),
            error: None,
        })
    }
    pub fn failing(e: StorageError) -> Arc<Self> {
        Arc::new(Self {
            log: None,
            writes: Mutex::default(),
            error: Some(e),
        })
    }
    pub fn writes(&self) -> Vec<(StorageKey, Vec<u8>)> {
        self.writes.lock().unwrap().clone()
    }
}

#[async_trait]
impl FixtureStorage for MemStorage {
    async fn write(&self, key: &StorageKey, bytes: &[u8]) -> Result<(), StorageError> {
        if let Some(log) = &self.log {
            push(log, "write");
        }
        if let Some(e) = self.error {
            return Err(e);
        }
        self.writes
            .lock()
            .unwrap()
            .push((key.clone(), bytes.to_vec()));
        Ok(())
    }
    async fn delete(&self, _key: &StorageKey) -> Result<DeleteOutcome, StorageError> {
        Ok(DeleteOutcome::AlreadyAbsent)
    }
    async fn inventory(&self, _max_entries: usize) -> Result<InventoryPage, StorageError> {
        Ok(InventoryPage {
            entries: Vec::new(),
            truncated: false,
        })
    }
}

// ---------------------------------------------------------------- capture adapter double

#[derive(Debug, Clone)]
pub(crate) enum Script {
    Ok,
    /// A real capture: components plus a package.
    Package,
    Fail,
    /// The Storage API is down: `CaptureError::StorageUnavailable`.
    FailStorage,
    /// Signals `entered`, waits for `release`, then follows the inner script.
    Block(Box<Script>),
}

/// Scripted `CaptureAdapter`: counts calls, can fail, can block until released.
#[derive(Debug)]
pub(crate) struct ScriptedAdapter {
    script: Script,
    log: Option<Log>,
    calls: AtomicUsize,
    contexts: Mutex<Vec<CaptureContext>>,
    pub entered: Notify,
    pub release: Notify,
}

impl ScriptedAdapter {
    pub fn new(script: Script) -> Arc<Self> {
        Arc::new(Self {
            script,
            log: None,
            calls: AtomicUsize::new(0),
            contexts: Mutex::default(),
            entered: Notify::new(),
            release: Notify::new(),
        })
    }
    pub fn logged(script: Script, log: Log) -> Arc<Self> {
        Arc::new(Self {
            script,
            log: Some(log),
            calls: AtomicUsize::new(0),
            contexts: Mutex::default(),
            entered: Notify::new(),
            release: Notify::new(),
        })
    }
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
    pub fn contexts(&self) -> Vec<CaptureContext> {
        self.contexts.lock().unwrap().clone()
    }
}

#[async_trait]
impl CaptureAdapter for ScriptedAdapter {
    async fn capture(&self, ctx: &CaptureContext) -> Result<CaptureOutcome, CaptureError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.contexts.lock().unwrap().push(ctx.clone());
        if let Some(log) = &self.log {
            push(log, "capture");
        }
        let mut script = self.script.clone();
        if let Script::Block(next) = script {
            self.entered.notify_one();
            self.release.notified().await;
            script = *next;
        }
        match script {
            Script::Ok => Ok(CaptureOutcome {
                components: contract_components(),
                package: None,
            }),
            Script::Package => Ok(CaptureOutcome {
                components: Components(vec![
                    ComponentState::new(ComponentName::Database, ComponentOutcome::Captured, None),
                    ComponentState::new(ComponentName::Auth, ComponentOutcome::Captured, None),
                    ComponentState::new(ComponentName::Storage, ComponentOutcome::Captured, None),
                ]),
                package: Some(crate::ports::capture::PackageInfo {
                    sha256: "a".repeat(64),
                    bytes: 1234,
                    manifest: serde_json::json!({"format_version": 1}),
                }),
            }),
            Script::FailStorage => Err(CaptureError::StorageUnavailable),
            _ => Err(CaptureError::Failed),
        }
    }
}

// ---------------------------------------------------------------- policy double

#[derive(Debug, Clone, Copy)]
pub(crate) enum PolicyMode {
    Allow,
    Deny,
    Error,
}

#[derive(Debug)]
pub(crate) struct PolicyDouble {
    mode: PolicyMode,
    log: Option<Log>,
    calls: Mutex<Vec<(String, Uuid)>>,
}

impl PolicyDouble {
    pub fn new(mode: PolicyMode) -> Arc<Self> {
        Arc::new(Self {
            mode,
            log: None,
            calls: Mutex::default(),
        })
    }
    pub fn logged(mode: PolicyMode, log: Log) -> Arc<Self> {
        Arc::new(Self {
            mode,
            log: Some(log),
            calls: Mutex::default(),
        })
    }
    pub fn calls(&self) -> Vec<(String, Uuid)> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl ClaimPolicy for PolicyDouble {
    async fn authorize_resource(
        &self,
        instance_id: &str,
        job_id: Uuid,
    ) -> Result<PolicyDecision, PolicyError> {
        if let Some(log) = &self.log {
            push(log, "policy");
        }
        self.calls
            .lock()
            .unwrap()
            .push((instance_id.to_owned(), job_id));
        match self.mode {
            PolicyMode::Allow => Ok(PolicyDecision::Allowed),
            PolicyMode::Deny => Ok(PolicyDecision::Denied),
            PolicyMode::Error => Err(PolicyError),
        }
    }
}

/// Wait until the adapter has been entered, or fail at once if the spawned worker task
/// finished without getting there (so a worker that does nothing is an assertion on its
/// result, not a timeout). The 30 s bound is a last-resort guard against a hang, never the
/// success path and never the expected red reason.
pub(crate) async fn wait_entered<T: std::fmt::Debug>(
    adapter: &ScriptedAdapter,
    task: &mut tokio::task::JoinHandle<T>,
) {
    tokio::select! {
        _ = adapter.entered.notified() => {}
        finished = &mut *task => {
            panic!("worker finished before reaching the capture adapter: {finished:?}");
        }
        _ = tokio::time::sleep(Duration::from_secs(30)) => {
            panic!("the worker neither reached the capture adapter nor finished");
        }
    }
}

/// Join a worker task under paused time with a 1 s bound that a pending tokio timer can
/// trip: a worker that never arms a tokio timeout for the deadline stalls forever on its
/// blocked adapter, and the paused clock then auto-advances this bound, so the missing
/// timer is an assertion failure and not a hang.
pub(crate) async fn join_within<T>(task: tokio::task::JoinHandle<T>) -> T {
    match tokio::time::timeout(Duration::from_secs(1), task).await {
        Ok(joined) => joined.expect("join"),
        Err(_) => panic!("the worker did not finish: the deadline is not enforced on tokio time"),
    }
}

// ---------------------------------------------------------------- package store double

/// In-memory `PackageStore`.
#[derive(Default)]
pub(crate) struct MemPackageStore {
    rows: Mutex<HashMap<Uuid, crate::ports::package_store::PackageRow>>,
    fail_insert: std::sync::atomic::AtomicBool,
}

impl std::fmt::Debug for MemPackageStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemPackageStore").finish_non_exhaustive()
    }
}

impl MemPackageStore {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn fail_inserts(&self) {
        self.fail_insert.store(true, Ordering::SeqCst);
    }

    pub fn all(&self) -> Vec<crate::ports::package_store::PackageRow> {
        self.rows.lock().unwrap().values().cloned().collect()
    }

    /// An uploaded package with a `passed` preflight for `target`.
    pub fn seed_preflighted(
        &self,
        target: &str,
        allocation_id: Uuid,
        expires_at: DateTime<Utc>,
    ) -> Uuid {
        use crate::ports::package_store::{
            PackageKind, PackageRow, PreflightStatus, PreflightVerdict,
        };
        let id = Uuid::new_v4();
        self.rows.lock().unwrap().insert(
            id,
            PackageRow {
                id,
                kind: PackageKind::Uploaded,
                instance_id: "source-1".to_owned(),
                actor_sub: "admin-sub-1".to_owned(),
                job_id: None,
                allocation_id,
                sha256: "b".repeat(64),
                bytes: 100,
                manifest: serde_json::json!({}),
                preflight: Some(PreflightVerdict {
                    status: PreflightStatus::Passed,
                    target: target.to_owned(),
                    reason_code: None,
                    report: None,
                }),
                created_at: t0(),
                expires_at,
            },
        );
        id
    }

    pub fn set_verdict(
        &self,
        id: Uuid,
        verdict: Option<crate::ports::package_store::PreflightVerdict>,
    ) {
        self.rows
            .lock()
            .unwrap()
            .get_mut(&id)
            .expect("package")
            .preflight = verdict;
    }
}

#[async_trait]
impl crate::ports::package_store::PackageStore for MemPackageStore {
    async fn insert(&self, p: crate::ports::package_store::NewPackage) -> Result<(), StoreError> {
        if self.fail_insert.load(Ordering::SeqCst) {
            return Err(StoreError::Persistence);
        }
        self.rows.lock().unwrap().insert(
            p.id,
            crate::ports::package_store::PackageRow {
                id: p.id,
                kind: p.kind,
                instance_id: p.instance_id,
                actor_sub: p.actor_sub,
                job_id: p.job_id,
                allocation_id: p.allocation_id,
                sha256: p.sha256,
                bytes: p.bytes,
                manifest: p.manifest,
                preflight: None,
                created_at: p.created_at,
                expires_at: p.expires_at,
            },
        );
        Ok(())
    }

    async fn get(
        &self,
        id: Uuid,
    ) -> Result<Option<crate::ports::package_store::PackageRow>, StoreError> {
        Ok(self.rows.lock().unwrap().get(&id).cloned())
    }

    async fn set_preflight(
        &self,
        id: Uuid,
        verdict: crate::ports::package_store::PreflightVerdict,
    ) -> Result<(), StoreError> {
        match self.rows.lock().unwrap().get_mut(&id) {
            Some(row) => {
                row.preflight = Some(verdict);
                Ok(())
            }
            None => Err(StoreError::NotFound),
        }
    }
}

// ---------------------------------------------------------------- restore adapter double

/// What a scripted restore adapter method does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Act {
    Ok,
    Fail,
    Checksum,
    /// Never completes: only a deadline ends it.
    Hang,
}

/// Scripted `RestoreAdapter`: every call is logged by name; `plan` says what the Nth call of a
/// method (1-based) does, everything else succeeds.
pub(crate) struct ScriptedRestore {
    calls: Mutex<Vec<&'static str>>,
    plan: Mutex<Vec<(&'static str, usize, Act)>>,
}

impl std::fmt::Debug for ScriptedRestore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptedRestore").finish_non_exhaustive()
    }
}

impl ScriptedRestore {
    pub fn new(plan: Vec<(&'static str, usize, Act)>) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::default(),
            plan: Mutex::new(plan),
        })
    }

    pub fn calls(&self) -> Vec<&'static str> {
        self.calls.lock().unwrap().clone()
    }

    async fn act(&self, name: &'static str) -> Result<(), crate::ports::restore::RestoreError> {
        use crate::ports::restore::RestoreError;
        let nth = {
            let mut calls = self.calls.lock().unwrap();
            calls.push(name);
            calls.iter().filter(|c| **c == name).count()
        };
        let act = self
            .plan
            .lock()
            .unwrap()
            .iter()
            .find(|(n, i, _)| *n == name && *i == nth)
            .map(|(_, _, a)| *a)
            .unwrap_or(Act::Ok);
        match act {
            Act::Ok => Ok(()),
            Act::Fail => Err(RestoreError::Failed),
            Act::Checksum => Err(RestoreError::ChecksumMismatch),
            Act::Hang => std::future::pending().await,
        }
    }
}

#[async_trait]
impl crate::ports::restore::RestoreAdapter for ScriptedRestore {
    async fn preflight(
        &self,
        _target: &str,
        _manifest: &serde_json::Value,
    ) -> Result<crate::ports::restore::PreflightOutcome, crate::ports::restore::RestoreError> {
        self.act("preflight").await?;
        Ok(crate::ports::restore::PreflightOutcome {
            passed: true,
            reason_code: None,
            report: serde_json::json!({}),
        })
    }
    async fn open(
        &self,
        _work: &crate::ports::restore::RestoreWork,
        _package: &StorageKey,
        _sha256: &str,
    ) -> Result<(), crate::ports::restore::RestoreError> {
        self.act("open").await
    }
    async fn apply_db(
        &self,
        _work: &crate::ports::restore::RestoreWork,
    ) -> Result<(), crate::ports::restore::RestoreError> {
        self.act("apply_db").await
    }
    async fn apply_storage(
        &self,
        _work: &crate::ports::restore::RestoreWork,
    ) -> Result<crate::ports::restore::StorageApplied, crate::ports::restore::RestoreError> {
        self.act("apply_storage").await?;
        Ok(crate::ports::restore::StorageApplied { restored: 1 })
    }
    async fn verify(
        &self,
        _work: &crate::ports::restore::RestoreWork,
    ) -> Result<(), crate::ports::restore::RestoreError> {
        self.act("verify").await
    }
    async fn close(&self, _work: &crate::ports::restore::RestoreWork) {
        self.calls.lock().unwrap().push("close");
    }
}
