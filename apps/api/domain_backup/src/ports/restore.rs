//! `RestoreAdapter` port (R8, R9, R10): everything that touches a restore target or a package
//! work directory. The worker owns the sequencing (recovery point, apply, verify, rollback) and
//! the job state; the adapter owns pg_restore, psql, the Storage API and the decrypted files.
//!
//! The adapter never executes anything from a package: it reads data only, after the manifest,
//! ZIP structure and tag have been verified.

use async_trait::async_trait;
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use super::fixture_storage::StorageKey;

/// One decrypted work directory: the recovery point and the rollback each get their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreWork {
    pub id: Uuid,
    /// The instance whose database and Storage are written.
    pub target_instance: String,
}

/// Safe failure classes; no path, SQL, host or credential text (R9, AC23).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RestoreError {
    /// The package failed verification (hash, tag, TOC or structure): the target was not touched.
    #[error("package verification failed")]
    PackageRejected,
    /// The package hash does not match the recorded one.
    #[error("checksum mismatch")]
    ChecksumMismatch,
    /// A step failed or its result did not verify.
    #[error("restore step failed")]
    Failed,
    #[error("target unavailable")]
    Unavailable,
}

/// What `apply_storage` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorageApplied {
    pub restored: u32,
}

/// The verdict of one preflight (R8): read-only checks against the target.
#[derive(Debug, Clone, PartialEq)]
pub struct PreflightOutcome {
    pub passed: bool,
    /// `None` when passed.
    pub reason_code: Option<String>,
    /// Counts and versions only, never data or secrets.
    pub report: Value,
}

#[async_trait]
pub trait RestoreAdapter: Send + Sync {
    /// Read-only compatibility checks of `manifest` against `target_instance`.
    async fn preflight(
        &self,
        target_instance: &str,
        manifest: &Value,
    ) -> Result<PreflightOutcome, RestoreError>;

    /// Verify and decrypt the package file into a private work directory. The target is not touched.
    async fn open(
        &self,
        work: &RestoreWork,
        package: &StorageKey,
        sha256: &str,
    ) -> Result<(), RestoreError>;

    /// Replace the database content (app schemas and auth) in one transaction.
    async fn apply_db(&self, work: &RestoreWork) -> Result<(), RestoreError>;

    /// Make the target Storage match the package: buckets, then objects.
    async fn apply_storage(&self, work: &RestoreWork) -> Result<StorageApplied, RestoreError>;

    /// Compare the target against the package manifest (counts and object checksums).
    async fn verify(&self, work: &RestoreWork) -> Result<(), RestoreError>;

    /// Wipe the work directory. Never fails the caller.
    async fn close(&self, work: &RestoreWork);
}
