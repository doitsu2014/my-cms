//! Upload routes over real or in-memory stores, a real staging directory, and switches for the
//! failures that matter: a refused audit row, a lost commit answer, a database outage, a check
//! that hangs or panics. Test-only.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::{DateTime, Utc};
use sea_orm::{DatabaseConnection, DatabaseTransaction};
use serde_json::Value;
use tokio::sync::Notify;
use uuid::Uuid;

use super::http::{BackupApiState, Files};
use super::test_support::*;
use crate::domain::clock::{Clock, SystemClock};
use crate::infra::db_allocation_store::DbAllocationStore;
use crate::infra::db_audit_sink::DbAuditSink;
use crate::infra::db_job_store::DbJobStore;
use crate::infra::db_package_store::DbPackageStore;
use crate::infra::db_retention_store::DbRetentionStore;
use crate::infra::fs_fixture_storage::FsFixtureStorage;
use crate::lifecycle::cleaner::Cleaner;
use crate::lifecycle::reconciler::{Reconciler, ReconcilerConfig};
use crate::lifecycle::sweeper::{Sweeper, SweeperConfig};
use crate::lifecycle::test_support::{new_log, MemAllocStore, MemPackageStore, ScriptedRestore};
use crate::package::testkit;
use crate::ports::allocation_store::*;
use crate::ports::audit::{AuditError, AuditEvent, AuditEventKind, AuditSink, SYSTEM_SCOPE};
use crate::ports::fixture_storage::StorageKey;
use crate::ports::job_store::{JobStore, ReasonCode, TransitionResult};
use crate::ports::package_store::{NewPackage, PackageStore};
use crate::ports::restore::RestoreAdapter;
use crate::ports::retention_store::RetentionStore;
use crate::test_db::{backup_test_db, BackupTestDb};

pub(crate) const TARGET: &str = "local-1";
const MIB: u64 = 1024 * 1024;

/// Counts upload audit rows that were written, and refuses the next `n` of them.
pub(crate) struct FaultyAudit {
    inner: Arc<dyn AuditSink>,
    refuse_uploads: AtomicUsize,
    written: std::sync::Mutex<Vec<AuditEventKind>>,
}

impl FaultyAudit {
    pub(crate) fn refuse_uploads(&self, n: usize) {
        self.refuse_uploads.store(n, Ordering::SeqCst);
    }

    pub(crate) fn count(&self, kind: AuditEventKind) -> usize {
        let written = self.written.lock().unwrap();
        written.iter().filter(|k| **k == kind).count()
    }
}

#[async_trait]
impl AuditSink for FaultyAudit {
    async fn record(
        &self,
        tx: Option<&DatabaseTransaction>,
        ev: AuditEvent,
    ) -> Result<(), AuditError> {
        let kind = ev.event;
        if kind == AuditEventKind::PackageUploaded && take_one(&self.refuse_uploads) {
            return Err(AuditError::Rejected);
        }
        self.inner.record(tx, ev).await?;
        self.written.lock().unwrap().push(kind);
        Ok(())
    }
}

fn take_one(left: &AtomicUsize) -> bool {
    left.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
        .is_ok()
}

/// Passes every call on, with switches for the ledger failures an upload must survive.
pub(crate) struct FaultyAllocs {
    inner: Arc<dyn AllocationStore>,
    down: AtomicBool,
    lose_answers: AtomicUsize,
    panics: AtomicUsize,
    hold: AtomicBool,
    entered: Notify,
    proceed: Notify,
    marks: AtomicUsize,
}

impl FaultyAllocs {
    fn new(inner: Arc<dyn AllocationStore>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            down: AtomicBool::new(false),
            lose_answers: AtomicUsize::new(0),
            panics: AtomicUsize::new(0),
            hold: AtomicBool::new(false),
            entered: Notify::new(),
            proceed: Notify::new(),
            marks: AtomicUsize::new(0),
        })
    }

    /// While down, a row cannot be read.
    pub(crate) fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// The next `n` uploads are committed, but the caller is told of an outage.
    pub(crate) fn lose_answers(&self, n: usize) {
        self.lose_answers.store(n, Ordering::SeqCst);
    }

    pub(crate) fn panic_next(&self, n: usize) {
        self.panics.store(n, Ordering::SeqCst);
    }

    /// Hold the next `mark_uploaded` until `proceed`; `wait_held` returns when it is there.
    pub(crate) fn hold(&self) {
        self.hold.store(true, Ordering::SeqCst);
    }

    pub(crate) async fn wait_held(&self) {
        tokio::time::timeout(Duration::from_secs(30), self.entered.notified())
            .await
            .expect("mark_uploaded was called");
    }

    pub(crate) fn proceed(&self) {
        self.proceed.notify_one();
    }

    /// How often `mark_uploaded` was called: once for every finished inspection.
    pub(crate) fn marks(&self) -> usize {
        self.marks.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl AllocationStore for FaultyAllocs {
    async fn register(
        &self,
        job: Option<Uuid>,
        bytes: u64,
        epoch: i64,
        expires: DateTime<Utc>,
    ) -> Result<Allocation, AllocationError> {
        self.inner.register(job, bytes, epoch, expires).await
    }
    async fn mark_written(&self, id: Uuid, ver: i64) -> Result<(), AllocationError> {
        self.inner.mark_written(id, ver).await
    }
    async fn mark_uploaded(
        &self,
        id: Uuid,
        ver: i64,
        package: NewPackage,
        audit: AuditEvent,
    ) -> Result<(), AllocationError> {
        self.marks.fetch_add(1, Ordering::SeqCst);
        if self.hold.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            self.proceed.notified().await;
        }
        assert!(!take_one(&self.panics), "scripted panic of the check task");
        self.inner.mark_uploaded(id, ver, package, audit).await?;
        if take_one(&self.lose_answers) {
            return Err(AllocationError::StoreUnavailable);
        }
        Ok(())
    }
    async fn release(&self, id: Uuid, ver: i64) -> Result<(), AllocationError> {
        self.inner.release(id, ver).await
    }
    async fn claim_for_delete(
        &self,
        id: Uuid,
        ver: i64,
    ) -> Result<Option<Allocation>, AllocationError> {
        self.inner.claim_for_delete(id, ver).await
    }
    async fn mark_deleted(&self, id: Uuid, ver: i64) -> Result<(), AllocationError> {
        self.inner.mark_deleted(id, ver).await
    }
    async fn record_cleanup_failure(
        &self,
        id: Uuid,
        ver: i64,
        reason: ReasonCode,
        now: DateTime<Utc>,
    ) -> Result<CleanupFailureOutcome, AllocationError> {
        self.inner
            .record_cleanup_failure(id, ver, reason, now)
            .await
    }
    async fn insert_orphan(
        &self,
        id: Uuid,
        key: &StorageKey,
        bytes: u64,
        now: DateTime<Utc>,
    ) -> Result<(), AllocationError> {
        self.inner.insert_orphan(id, key, bytes, now).await
    }
    async fn due_for_cleanup(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<Allocation>, AllocationError> {
        self.inner.due_for_cleanup(now).await
    }
    async fn totals(&self) -> Result<AllocationTotals, AllocationError> {
        self.inner.totals().await
    }
    async fn get(&self, id: Uuid) -> Result<Option<Allocation>, AllocationError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(AllocationError::StoreUnavailable);
        }
        self.inner.get(id).await
    }
    async fn list_for_reconciliation(&self) -> Result<Vec<AllocationRecoveryRow>, AllocationError> {
        self.inner.list_for_reconciliation().await
    }
    async fn reconcile_state(
        &self,
        id: Uuid,
        expected: (AllocationState, i64, i64),
        to: AllocationState,
        now: DateTime<Utc>,
    ) -> Result<TransitionResult, AllocationError> {
        self.inner.reconcile_state(id, expected, to, now).await
    }
}

/// The router, its stores and the background parts that act on the same ledger.
pub(crate) struct Rig {
    pub app: axum::Router,
    pub state: BackupApiState,
    pub files: Files,
    pub allocs: Arc<FaultyAllocs>,
    pub audit: Arc<FaultyAudit>,
    pub packages: Arc<dyn PackageStore>,
    pub reconciler: Arc<Reconciler>,
    pub sweeper: Sweeper,
    ready: ReadyApp,
    db: Option<BackupTestDb>,
}

impl Rig {
    /// In-memory ledger and package index; `total` is the whole storage budget in bytes.
    pub(crate) async fn memory_with_budget(tag: &str, total: u64) -> Self {
        let ready = ready_offline_with(tag, SpyAudit::recording(), &[(TARGET, "local")]).await;
        let audit = Self::audit(SpyAudit::recording());
        let packages = MemPackageStore::new();
        let ledger = MemAllocStore::with_limits(new_log(), 256 * MIB, total)
            .with_uploads(packages.clone(), audit.clone());
        let jobs = ready.store.clone();
        Self::build(
            ready,
            None,
            audit,
            ledger,
            packages,
            jobs,
            Arc::new(NoRetention),
        )
    }

    pub(crate) async fn memory(tag: &str) -> Self {
        Self::memory_with_budget(tag, 1024 * MIB).await
    }

    /// The production stores on PostgreSQL.
    pub(crate) async fn database(tag: &str) -> Self {
        let ready = ready_offline_with(tag, SpyAudit::recording(), &[(TARGET, "local")]).await;
        let db = backup_test_db().await;
        let conn = db.conn.clone();
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let audit = Self::audit(Arc::new(DbAuditSink::new(conn.clone())));
        let ledger = Arc::new(DbAllocationStore::new(
            conn.clone(),
            audit.clone(),
            clock.clone(),
            SYSTEM_SCOPE,
            AllocationLimits::default(),
        ));
        let packages = Arc::new(DbPackageStore::new(conn.clone()));
        let jobs = Arc::new(DbJobStore::new(conn.clone(), audit.clone(), clock));
        let retention = Arc::new(DbRetentionStore::new(conn, audit.clone(), SYSTEM_SCOPE));
        Self::build(ready, Some(db), audit, ledger, packages, jobs, retention)
    }

    fn audit(inner: Arc<dyn AuditSink>) -> Arc<FaultyAudit> {
        Arc::new(FaultyAudit {
            inner,
            refuse_uploads: AtomicUsize::new(0),
            written: Default::default(),
        })
    }

    fn build(
        ready: ReadyApp,
        db: Option<BackupTestDb>,
        audit: Arc<FaultyAudit>,
        ledger: Arc<dyn AllocationStore>,
        packages: Arc<dyn PackageStore>,
        jobs: Arc<dyn JobStore>,
        retention: Arc<dyn RetentionStore>,
    ) -> Self {
        let allocs = FaultyAllocs::new(ledger);
        let storage = Arc::new(FsFixtureStorage::open(&ready.root, allocs.clone()).unwrap());
        let files = Files {
            storage: storage.clone(),
            allocs: allocs.clone(),
            packages: packages.clone(),
            restore: ScriptedRestore::new(vec![]),
            keys: testkit::ring(),
            uploads: Arc::default(),
        };
        let reconciler = Arc::new(Reconciler::new(
            jobs.clone(),
            allocs.clone(),
            storage,
            audit.clone(),
            ReconcilerConfig::new(SYSTEM_SCOPE),
        ));
        let sweeper = Sweeper::new(
            jobs.clone(),
            allocs.clone(),
            retention,
            reconciler.clone(),
            SweeperConfig::default(),
        );
        let state = ready
            .state
            .clone()
            .with_persistence(jobs, audit.clone())
            .with_files(files.clone());
        Self {
            app: app_from_state(state.clone()),
            state,
            files,
            allocs,
            audit,
            packages,
            reconciler,
            sweeper,
            ready,
            db,
        }
    }

    fn rebuild_app(&mut self) {
        self.state = self.state.clone().with_files(self.files.clone());
        self.app = app_from_state(self.state.clone());
    }

    /// Preflight against `restore` instead of a scripted target.
    pub(crate) fn use_restore(&mut self, restore: Arc<dyn RestoreAdapter>) {
        self.files.restore = restore;
        self.rebuild_app();
    }

    /// A succeeded backup job whose package can be downloaded; for a rig in memory.
    pub(crate) fn seed_backup_job(&self, package: Uuid) -> Uuid {
        self.ready
            .store
            .seed_succeeded_backup(TARGET, Some(package))
    }

    /// Lose all sessions and do what the runtime does at start.
    pub(crate) async fn restart(&mut self) {
        self.files.uploads = Arc::default();
        self.rebuild_app();
        let now = SystemClock.now();
        self.reconciler.reconcile(2, now).await.expect("reconcile");
        self.sweep_and_clean(now).await;
    }

    pub(crate) fn conn(&self) -> &DatabaseConnection {
        &self.db.as_ref().expect("a database rig").conn
    }

    pub(crate) fn root(&self) -> &std::path::Path {
        &self.ready.root
    }

    pub(crate) async fn send(&self, request: Request<Body>) -> (StatusCode, Value) {
        json_of(send(&self.app, request).await).await
    }

    pub(crate) async fn allocations(&self) -> Vec<AllocationRecoveryRow> {
        self.allocs.list_for_reconciliation().await.unwrap()
    }

    pub(crate) async fn states(&self) -> Vec<AllocationState> {
        let rows = self.allocations().await;
        rows.iter().map(|row| row.allocation.state).collect()
    }

    /// Allocations that a package row points to.
    pub(crate) async fn package_count(&self) -> usize {
        let rows = self.allocations().await;
        rows.iter().filter(|row| row.has_package).count()
    }

    /// Names in the staging directory.
    pub(crate) fn stored_files(&self) -> Vec<String> {
        std::fs::read_dir(self.ready.root.join("alloc"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// What the runtime's periodic tick does, as if it ran at `now`.
    pub(crate) async fn sweep_and_clean(&self, now: DateTime<Utc>) {
        self.sweeper.sweep(1, now).await.expect("sweep");
        Cleaner::new(self.files.allocs.clone(), self.files.storage.clone())
            .clean_due(now)
            .await
            .expect("clean");
    }
}

/// The one-request upload route.
pub(crate) fn whole_upload(body: impl Into<Body>) -> Request<Body> {
    builder("POST", "/backup/packages?target=local-1")
        .header("content-type", "application/zip")
        .body(body.into())
        .unwrap()
}

/// A body whose first bytes arrive and whose rest never does.
pub(crate) fn stalled_body(first: &'static [u8]) -> Body {
    use futures_util::StreamExt;
    let start = futures_util::stream::iter([Ok::<_, std::io::Error>(first)]);
    Body::from_stream(start.chain(futures_util::stream::pending()))
}
