//! `CaptureAdapter` port (FN-17; IFC section 9). The worker hands the adapter the
//! opaque storage key of an allocation it has already registered (register before
//! write); the adapter writes the synthetic fixture through `FixtureStorage` and
//! reports component outcomes. `PgStorageCaptureAdapter` is the real implementation: it streams an
//! encrypted package into the allocation's file and returns its `PackageInfo`.

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

use super::fixture_storage::StorageKey;
use super::job_store::{Components, ReasonCode};

/// What the adapter may know about the job. No paths, no credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureContext {
    pub job_id: Uuid,
    pub instance_id: String,
    pub correlation_id: String,
    /// Opaque key of the allocation registered for this capture.
    pub storage_key: StorageKey,
}

/// The package a real capture wrote into the allocation's file.
#[derive(Debug, Clone, PartialEq)]
pub struct PackageInfo {
    /// SHA-256 of the whole ZIP file, lowercase hex.
    pub sha256: String,
    pub bytes: u64,
    /// The plaintext manifest (never contains a secret).
    pub manifest: serde_json::Value,
}

/// Component outcomes the adapter reports (IFC section 2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct CaptureOutcome {
    pub components: Components,
    /// `Some` for a real capture, `None` for the legacy synthetic fixture.
    pub package: Option<PackageInfo>,
}

/// Carries no detail. `Failed` is any capture failure (job reason `ADAPTER_ERROR`);
/// `StorageUnavailable` is a Storage API outage (job reason `STORAGE_UNAVAILABLE`).
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CaptureError {
    #[error("capture failed")]
    Failed,
    #[error("storage unavailable")]
    StorageUnavailable,
}

impl CaptureError {
    /// The job reason for this failure; every caller of `capture` maps through here.
    pub fn reason_code(&self) -> ReasonCode {
        match self {
            Self::Failed => ReasonCode::AdapterError,
            Self::StorageUnavailable => ReasonCode::StorageUnavailable,
        }
    }
}

#[async_trait]
pub trait CaptureAdapter: Send + Sync {
    async fn capture(&self, ctx: &CaptureContext) -> Result<CaptureOutcome, CaptureError>;
}
