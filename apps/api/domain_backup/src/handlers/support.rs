//! Helpers shared by the download, upload, preflight and restore handlers: safe error bodies,
//! audit rows, and the package lookup that every package route starts with.

// An axum `Response` is the error type of every handler helper here.
#![allow(clippy::result_large_err)]

use std::time::Duration;

use axum::response::{IntoResponse, Response};
use domain_interface::AuthenticatedActor;
use uuid::Uuid;

use crate::domain::clock::{Clock, SystemClock};
use crate::domain::error::{AppError, CoarseErrorCode};
use crate::domain::metrics::{MetricErrorCode, MetricOutcome};
use crate::domain::response::{project_error, SafeErrorBody};
use crate::handlers::http::{store_error, BackupApiState};
use crate::ports::audit::{AuditEvent, AuditEventKind, AuditOutcome};
use crate::ports::package_store::PackageRow;

/// A denial audit write is attempted for at most this long; the denial never waits longer.
const AUDIT_ATTEMPT_LIMIT: Duration = Duration::from_secs(2);

/// A safe error body: fixed message, stable reason code, no internals.
pub(crate) fn fail(
    code: CoarseErrorCode,
    reason: &str,
    message: &str,
    correlation_id: &str,
) -> Response {
    SafeErrorBody {
        error_code: code,
        errors: vec![message.to_owned()],
        reason_code: reason.to_owned(),
        correlation_id: correlation_id.to_owned(),
    }
    .into_response()
}

pub(crate) fn package_not_found(correlation_id: &str) -> Response {
    fail(
        CoarseErrorCode::NotFound,
        "PACKAGE_NOT_FOUND",
        "Package not found.",
        correlation_id,
    )
}

pub(crate) fn unavailable(reason: &'static str, correlation_id: &str) -> Response {
    project_error(
        &AppError::Unavailable {
            reason_code: reason,
        },
        correlation_id,
    )
    .into_response()
}

/// One line for a failed upload. It never names the file or a token.
pub(crate) fn log_failed_upload(reason: &str, correlation_id: &str, bytes_received: u64) {
    tracing::warn!(
        reason,
        correlation_id,
        bytes_received,
        "backup upload failed"
    );
}

/// What an audit row says; everything else comes from the actor and the request.
#[derive(Clone, Copy)]
pub(crate) struct Audit<'a> {
    pub kind: AuditEventKind,
    pub outcome: AuditOutcome,
    pub operation: &'a str,
    /// The instance acted on (the target for upload, preflight and restore).
    pub instance_id: &'a str,
    pub source_instance_id: Option<&'a str>,
    pub job_id: Option<Uuid>,
    pub package_id: Option<Uuid>,
    pub reason: Option<&'a str>,
}

pub(crate) fn audit_event(
    actor: &AuthenticatedActor,
    correlation_id: &str,
    audit: Audit<'_>,
) -> AuditEvent {
    AuditEvent {
        occurred_at: SystemClock.now(),
        actor_sub: Some(actor.user_id.clone()),
        instance_id: audit.instance_id.to_owned(),
        source_instance_id: audit.source_instance_id.map(str::to_owned),
        job_id: audit.job_id,
        package_id: audit.package_id,
        allocation_id: None,
        operation: audit.operation.to_owned(),
        event: audit.kind,
        outcome: audit.outcome,
        reason_code: audit.reason.map(str::to_owned),
        digest: None,
        correlation_id: correlation_id.to_owned(),
    }
}

/// Write the audit row an operation needs before it may proceed (R11). A failed write is a
/// 503 `AUDIT_UNAVAILABLE`.
pub(crate) async fn audit_required(
    state: &BackupApiState,
    actor: &AuthenticatedActor,
    correlation_id: &str,
    audit: Audit<'_>,
) -> Result<(), Response> {
    state
        .audit
        .record(None, audit_event(actor, correlation_id, audit))
        .await
        .map_err(|_| {
            state.record_metric(MetricOutcome::Refused, MetricErrorCode::AuditUnavailable);
            unavailable("AUDIT_UNAVAILABLE", correlation_id)
        })
}

/// Attempt a refusal's audit row; the refusal is returned whether or not it lands.
pub(crate) async fn audit_attempt(
    state: &BackupApiState,
    actor: &AuthenticatedActor,
    correlation_id: &str,
    audit: Audit<'_>,
) {
    let _ = tokio::time::timeout(
        AUDIT_ATTEMPT_LIMIT,
        state
            .audit
            .record(None, audit_event(actor, correlation_id, audit)),
    )
    .await;
}

/// The package behind a package id, for a caller allowed to see it. A malformed id, an unknown
/// package and one of an instance outside the allowlist are the same 404 (AC24).
pub(crate) async fn find_package(
    state: &BackupApiState,
    raw_id: &str,
    correlation_id: &str,
) -> Result<PackageRow, Response> {
    let not_found = || {
        state.record_metric(MetricOutcome::Refused, MetricErrorCode::NotFound);
        package_not_found(correlation_id)
    };
    let id = Uuid::parse_str(raw_id).map_err(|_| not_found())?;
    let files = state
        .files
        .as_ref()
        .ok_or_else(|| unavailable("STORE_UNAVAILABLE", correlation_id))?;
    let row = match files.packages.get(id).await {
        Ok(Some(row)) => row,
        Ok(None) => return Err(not_found()),
        Err(error) => return Err(store_error(error, correlation_id)),
    };
    let allowed = state
        .policy()
        .is_some_and(|policy| policy.authorize_resource(&row.instance_id).is_ok());
    if allowed {
        Ok(row)
    } else {
        Err(not_found())
    }
}

/// The wire shape of a package (`apps/web` `packageSchema`). The source comes from the manifest,
/// not from the allowlist: an uploaded package may come from any instance.
pub(crate) fn package_json(row: &PackageRow) -> serde_json::Value {
    let source = &row.manifest["source"];
    serde_json::json!({
        "id": row.id,
        "target_instance_id": row.instance_id,
        "bytes": row.bytes,
        "sha256": row.sha256,
        "expires_at": row.expires_at,
        "created_at": row.created_at,
        "source": {
            "instance_id": source["instance_id"],
            "label": source["label"],
            "environment": source["environment"],
        },
    })
}
