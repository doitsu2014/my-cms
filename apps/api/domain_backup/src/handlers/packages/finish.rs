//! The end of every upload, for the one-request route and for uploads in parts: inspect the
//! ZIP, then store the written state, the package and its audit row in one transaction.

use axum::response::Response;
use chrono::Duration as ChronoDuration;
use domain_interface::AuthenticatedActor;
use uuid::Uuid;

use crate::domain::clock::{Clock, SystemClock};
use crate::domain::config::BackupConfig;
use crate::domain::error::CoarseErrorCode;
use crate::domain::metrics::{MetricErrorCode, MetricOutcome};
use crate::handlers::http::{BackupApiState, Files};
use crate::handlers::support::{audit_attempt, audit_event, fail, unavailable, Audit};
use crate::lifecycle::cleaner::Cleaner;
use crate::package::{inspect, Limits};
use crate::ports::allocation_store::{Allocation, AllocationError};
use crate::ports::audit::{AuditEventKind, AuditOutcome};
use crate::ports::package_store::{NewPackage, PackageKind, PackageRow};

/// How long an uploaded package stays usable (R13).
const PACKAGE_TTL: ChronoDuration = ChronoDuration::hours(24);
/// How long an unfinished upload may keep its reservation.
pub(crate) const UNFINISHED_UPLOAD_TTL: ChronoDuration = ChronoDuration::hours(2);

/// A completely received file whose allocation is still `registered`.
#[derive(Debug, Clone)]
pub(crate) struct ReceivedUpload {
    /// Chosen before the first attempt, so that a repeated attempt cannot make a second package.
    pub package_id: Uuid,
    pub target: String,
    pub allocation: Allocation,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FinishError {
    /// The ZIP is not an acceptable package; the reason code says why.
    Rejected(&'static str),
    /// The allocation was released meanwhile.
    Lost,
    /// Nothing was stored: an upload that cannot be audited is not accepted.
    AuditUnavailable,
    /// Nothing was stored, or the commit answer was lost.
    StoreUnavailable,
}

impl FinishError {
    pub(crate) fn reason_code(self) -> &'static str {
        match self {
            Self::Rejected(reason) => reason,
            Self::Lost => "UPLOAD_NOT_FOUND",
            Self::AuditUnavailable => "AUDIT_UNAVAILABLE",
            Self::StoreUnavailable => "STORE_UNAVAILABLE",
        }
    }

    pub(crate) fn into_response(self, state: &BackupApiState, correlation_id: &str) -> Response {
        match self {
            Self::Rejected(reason) => {
                state.record_metric(MetricOutcome::Refused, MetricErrorCode::ValidationError);
                fail(
                    CoarseErrorCode::Unprocessable,
                    reason,
                    "The package was rejected.",
                    correlation_id,
                )
            }
            Self::AuditUnavailable => {
                state.record_metric(MetricOutcome::Refused, MetricErrorCode::AuditUnavailable);
                unavailable("AUDIT_UNAVAILABLE", correlation_id)
            }
            Self::Lost | Self::StoreUnavailable => unavailable("STORE_UNAVAILABLE", correlation_id),
        }
    }
}

/// Inspect and store one received upload. On an error no package exists, except after
/// `StoreUnavailable`, when the caller must look up `package_id`. The allocation is not released.
pub(crate) async fn finish_upload(
    state: &BackupApiState,
    files: &Files,
    config: &BackupConfig,
    actor: &AuthenticatedActor,
    correlation_id: &str,
    upload: &ReceivedUpload,
) -> Result<PackageRow, FinishError> {
    let limits = Limits::for_budget(
        config.bounds().alloc_max_bytes(),
        config.max_storage_objects(),
    );
    let file = files
        .storage
        .open_file(&upload.allocation.storage_key)
        .await
        .map_err(|_| FinishError::StoreUnavailable)?;
    // Structure only: no key is used and nothing is decrypted at upload.
    let inspected = tokio::task::spawn_blocking(move || inspect(file, &limits))
        .await
        .map_err(|_| FinishError::StoreUnavailable)?;
    let audit = Audit {
        kind: AuditEventKind::PackageUploaded,
        outcome: AuditOutcome::Success,
        operation: "upload",
        instance_id: &upload.target,
        source_instance_id: None,
        job_id: None,
        package_id: None,
        reason: None,
    };
    let manifest = match inspected {
        Ok(inspected) => inspected.manifest,
        Err(reject) => {
            let reason = reject.reason_code();
            let denied = Audit {
                kind: AuditEventKind::PreflightRejected,
                outcome: AuditOutcome::Denied,
                reason: Some(reason),
                ..audit
            };
            audit_attempt(state, actor, correlation_id, denied).await;
            return Err(FinishError::Rejected(reason));
        }
    };
    let now = SystemClock.now();
    let package = NewPackage {
        id: upload.package_id,
        kind: PackageKind::Uploaded,
        instance_id: upload.target.clone(),
        actor_sub: actor.user_id.clone(),
        job_id: None,
        allocation_id: upload.allocation.id,
        sha256: upload.sha256.clone(),
        bytes: i64::try_from(upload.bytes).map_err(|_| FinishError::StoreUnavailable)?,
        manifest: serde_json::to_value(&manifest).map_err(|_| FinishError::StoreUnavailable)?,
        created_at: now,
        expires_at: now + PACKAGE_TTL,
    };
    let event = audit_event(
        actor,
        correlation_id,
        Audit {
            source_instance_id: Some(&manifest.source.instance_id),
            package_id: Some(upload.package_id),
            ..audit
        },
    );
    files
        .allocs
        .mark_uploaded(
            upload.allocation.id,
            upload.allocation.state_version,
            package,
            event,
        )
        .await
        .map_err(|error| match error {
            AllocationError::Lost => FinishError::Lost,
            AllocationError::AuditUnavailable => FinishError::AuditUnavailable,
            _ => FinishError::StoreUnavailable,
        })?;
    match files.packages.get(upload.package_id).await {
        Ok(Some(row)) => Ok(row),
        _ => Err(FinishError::StoreUnavailable),
    }
}

/// Free an unfinished upload now: release the reservation as it was before finishing, then
/// delete the file. A stored package is never touched, because storing it changes the version.
/// What fails here is left to the expiry and the periodic cleanup.
pub(crate) async fn discard_upload(files: &Files, allocation: &Allocation) {
    let _ = files
        .allocs
        .release(allocation.id, allocation.state_version)
        .await;
    let cleaner = Cleaner::new(files.allocs.clone(), files.storage.clone());
    let _ = cleaner.clean_one(allocation.id, SystemClock.now()).await;
}
