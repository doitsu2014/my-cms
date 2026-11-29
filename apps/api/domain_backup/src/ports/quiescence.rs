//! FN-002 / IF-006 writer-control contract. Concrete controls must be supplied by the
//! approved disposable-stack integration; a test double is not proof of live writer fencing.

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

/// Closed set of writer planes that a complete quiescence plan must cover.
/// A complete list here is necessary, not evidence that concrete adapters fence them.
pub const REQUIRED_WRITER_PLANES: [&str; 6] = [
    "cms_api",
    "cms_background",
    "gotrue",
    "storage_api",
    "postgres_direct",
    "storage_volume",
];

/// Safe failure taxonomy for write fencing; deliberately carries no raw service details.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum QuiescenceError {
    #[error("quiescence unavailable")]
    Unavailable,
    #[error("quiescence budget is invalid")]
    InvalidBudget,
    #[error("writer inventory is incomplete")]
    InventoryIncomplete,
    #[error("writer control acquisition failed")]
    AcquireFailed,
    #[error("writer fence verification failed")]
    VerifyFailed,
    #[error("quiescence acquisition timed out")]
    Timeout,
    #[error("writer fence release failed")]
    ReleaseFailed,
    #[error("quiescence lease is invalid")]
    InvalidLease,
    #[error("write outage exceeded the approved bound")]
    OutageBoundExceeded,
}

/// One controllable writer plane. `release` must be idempotent, including when `acquire`
/// timed out or failed after applying its fence. Implementations must use no caller data
/// other than the opaque job reference, and must never log service paths or credentials.
#[async_trait]
pub trait WriterControl: Send + Sync {
    fn plane(&self) -> &'static str;
    async fn acquire(&self, job_id: Uuid) -> Result<(), QuiescenceError>;
    async fn verify_held(&self, job_id: Uuid) -> Result<(), QuiescenceError>;
    async fn release(&self, job_id: Uuid) -> Result<(), QuiescenceError>;
}

/// An opaque, job-scoped lease created only after every required control is acquired and
/// verified. Callers cannot construct or extend one from HTTP input.
#[derive(Debug)]
pub struct QuiescenceLease {
    job_id: Uuid,
    acquired_planes: Vec<&'static str>,
    outage_started_at: std::time::Instant,
    outage_budget: std::time::Duration,
}

impl QuiescenceLease {
    pub(crate) fn new(
        job_id: Uuid,
        acquired_planes: Vec<&'static str>,
        outage_started_at: std::time::Instant,
        outage_budget: std::time::Duration,
    ) -> Self {
        Self {
            job_id,
            acquired_planes,
            outage_started_at,
            outage_budget,
        }
    }

    pub fn job_id(&self) -> Uuid {
        self.job_id
    }

    pub fn acquired_planes(&self) -> &[&'static str] {
        &self.acquired_planes
    }

    pub fn outage_elapsed(&self) -> std::time::Duration {
        self.outage_started_at.elapsed()
    }

    pub fn outage_budget(&self) -> std::time::Duration {
        self.outage_budget
    }
}

/// Evidence emitted only after all controls report release success.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseEvidence {
    pub job_id: Uuid,
    pub resumed_planes: Vec<&'static str>,
    pub outage_millis: u128,
}

/// Coordinator contract: acquire and verify all planes before capture, re-verify immediately
/// before export, and attempt reverse-order release on every error path.
#[async_trait]
pub trait WriteQuiescence: Send + Sync {
    async fn acquire(
        &self,
        job_id: Uuid,
        budget: std::time::Duration,
    ) -> Result<QuiescenceLease, QuiescenceError>;
    async fn verify_held(&self, lease: &QuiescenceLease) -> Result<(), QuiescenceError>;
    async fn release(&self, lease: QuiescenceLease) -> Result<ReleaseEvidence, QuiescenceError>;
}
