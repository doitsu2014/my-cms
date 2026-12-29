//! Uploads in parts: `POST /backup/uploads`, `PUT .../parts/{n}`, `GET`, `POST .../complete` and
//! `DELETE`. A part is small enough for every proxy on the way, and a cut connection loses one
//! part at most. The package is checked and stored exactly as for `POST /backup/packages`.

mod begin;
mod cancel;
mod complete;
mod part;
pub(crate) mod session;
#[cfg(test)]
mod tests;

pub(crate) use begin::begin;
pub(crate) use cancel::{cancel, close_ended_sessions};
pub(crate) use complete::complete;
pub(crate) use part::part;

use std::sync::Arc;

use axum::extract::{Extension, Path};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use domain_interface::AuthenticatedActor;
use serde_json::json;
use uuid::Uuid;

use self::session::{Inner, PartRefusal, Phase, Session, PART_SIZE};
use crate::domain::clock::{Clock, SystemClock};
use crate::domain::error::CoarseErrorCode;
use crate::domain::metrics::{MetricErrorCode, MetricOutcome};
use crate::domain::response::project_error;
use crate::handlers::http::{BackupApiState, Files};
use crate::handlers::packages::finish::{discard_upload, FinishError};
use crate::handlers::support::{fail, log_failed_upload};
use crate::ports::allocation_store::AllocationState;

/// Every way an upload request can be refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UploadError {
    Malformed,
    Empty,
    TargetNotAllowed,
    TooLarge,
    /// The storage budget has no room for this upload.
    NoSpace,
    /// Unknown, expired, released or another person's session: always the same answer.
    NotFound,
    /// The session is being checked and cannot be replaced or cancelled now.
    Busy,
    Incomplete,
    Part(PartRefusal),
    PartChecksum,
    /// The body did not arrive in time.
    Timeout,
    Finish(FinishError),
    /// The ledger or the staging directory cannot be used now; the session stays.
    Unavailable,
}

impl UploadError {
    /// Status class, reason code, message and metric label.
    fn answer(self) -> (CoarseErrorCode, &'static str, &'static str, MetricErrorCode) {
        use CoarseErrorCode as Code;
        use MetricErrorCode as Metric;
        const INVALID: &str = "Request is invalid.";
        const CONFLICT: &str = "The request conflicts with the state of the upload.";
        const BAD_PART: &str = "The part was rejected.";
        const UNAVAILABLE: &str = "The backup service is unavailable.";
        match self {
            Self::Malformed => (
                Code::ValidationError,
                "MALFORMED_REQUEST",
                INVALID,
                Metric::ValidationError,
            ),
            Self::Empty => (
                Code::ValidationError,
                "UPLOAD_EMPTY",
                INVALID,
                Metric::ValidationError,
            ),
            Self::TargetNotAllowed => (
                Code::ValidationError,
                "INSTANCE_NOT_ALLOWED",
                INVALID,
                Metric::ValidationError,
            ),
            Self::TooLarge => (
                Code::PayloadTooLarge,
                "PAYLOAD_TOO_LARGE",
                "The package is too large.",
                Metric::PayloadTooLarge,
            ),
            Self::NoSpace => (
                Code::Unavailable,
                "ALLOCATION_LIMIT",
                UNAVAILABLE,
                Metric::StoreUnavailable,
            ),
            Self::NotFound | Self::Finish(FinishError::Lost) => (
                Code::NotFound,
                "UPLOAD_NOT_FOUND",
                "Upload not found.",
                Metric::NotFound,
            ),
            Self::Busy => (Code::Conflict, "UPLOAD_BUSY", CONFLICT, Metric::Conflict),
            Self::Incomplete => (
                Code::Conflict,
                "UPLOAD_INCOMPLETE",
                CONFLICT,
                Metric::Conflict,
            ),
            Self::Part(PartRefusal::OutOfOrder) => (
                Code::Conflict,
                "PART_OUT_OF_ORDER",
                CONFLICT,
                Metric::Conflict,
            ),
            Self::Part(PartRefusal::Conflict) => {
                (Code::Conflict, "PART_CONFLICT", CONFLICT, Metric::Conflict)
            }
            Self::Part(PartRefusal::LengthMismatch) => (
                Code::Unprocessable,
                "PART_LENGTH_MISMATCH",
                BAD_PART,
                Metric::ValidationError,
            ),
            Self::PartChecksum => (
                Code::Unprocessable,
                "PART_CHECKSUM_MISMATCH",
                BAD_PART,
                Metric::ValidationError,
            ),
            Self::Timeout => (
                Code::RequestTimeout,
                "REQUEST_TIMEOUT",
                "The upload took too long.",
                Metric::ValidationError,
            ),
            Self::Finish(FinishError::Rejected(reason)) => (
                Code::Unprocessable,
                reason,
                "The package was rejected.",
                Metric::ValidationError,
            ),
            Self::Finish(FinishError::AuditUnavailable) => (
                Code::Unavailable,
                "AUDIT_UNAVAILABLE",
                UNAVAILABLE,
                Metric::AuditUnavailable,
            ),
            Self::Unavailable | Self::Finish(FinishError::StoreUnavailable) => (
                Code::Unavailable,
                "STORE_UNAVAILABLE",
                UNAVAILABLE,
                Metric::StoreUnavailable,
            ),
        }
    }

    /// The safe answer, with its metric and one log line.
    pub(crate) fn into_response(
        self,
        state: &BackupApiState,
        correlation_id: &str,
        bytes_received: u64,
    ) -> Response {
        let (code, reason, message, metric) = self.answer();
        state.record_metric(MetricOutcome::Refused, metric);
        log_failed_upload(reason, correlation_id, bytes_received);
        fail(code, reason, message, correlation_id)
    }
}

/// One request: who asks, and what its answers and log lines share.
#[derive(Clone)]
struct Call {
    state: Arc<BackupApiState>,
    files: Files,
    actor: AuthenticatedActor,
    correlation_id: String,
}

impl Call {
    /// `Err` is the finished answer when backup cannot serve anything now.
    #[allow(clippy::result_large_err)]
    fn new(state: Arc<BackupApiState>, actor: AuthenticatedActor) -> Result<Self, Response> {
        let correlation_id = state.correlation_id();
        if let Some(error) = state.operational_error() {
            state.record_refusal(&error);
            return Err(project_error(&error, &correlation_id).into_response());
        }
        let files = state.files.clone();
        let call = |files| Self {
            state,
            files,
            actor,
            correlation_id: correlation_id.clone(),
        };
        match files {
            Some(files) => Ok(call(files)),
            None => Err(crate::handlers::support::unavailable(
                "STORE_UNAVAILABLE",
                &correlation_id,
            )),
        }
    }

    fn session(&self, id: &str) -> Result<Arc<Session>, UploadError> {
        let id = Uuid::parse_str(id).map_err(|_| UploadError::NotFound)?;
        self.files
            .uploads
            .find(&self.actor.user_id, id)
            .ok_or(UploadError::NotFound)
    }

    fn refuse(&self, error: UploadError, bytes_received: u64) -> Response {
        error.into_response(&self.state, &self.correlation_id, bytes_received)
    }
}

/// Bytes stored so far, for a log line; 0 when the session is in use elsewhere.
fn received(session: &Session) -> u64 {
    let inner = session.inner.try_lock();
    inner.map_or(0, |inner| inner.progress.received())
}

fn upload_json(session: &Session, inner: &Inner) -> serde_json::Value {
    json!({
        "upload": {
            "id": session.id,
            "target_instance_id": session.target,
            "bytes": session.total,
            "received_bytes": inner.progress.received(),
            "part_size": PART_SIZE,
            "expires_at": session.expires_at,
        }
    })
}

/// Bring a session up to date with the ledger before it is used; the caller holds its lock.
///
/// Only a `Receiving` session depends on its reservation. When the row is no longer
/// `registered`, either an earlier complete call did store the package although its commit
/// answer was lost, or the reservation was released and the session is over.
async fn refresh(files: &Files, session: &Session, inner: &mut Inner) -> Result<(), UploadError> {
    let expired = session.expires_at <= SystemClock.now();
    match inner.phase {
        Phase::Receiving => {}
        Phase::Checking(_) => return Ok(()),
        Phase::Completed | Phase::Refused(_) if !expired => return Ok(()),
        Phase::Completed | Phase::Refused(_) | Phase::Ended => {
            inner.end();
            files.uploads.remove(session);
            return Err(UploadError::NotFound);
        }
    }
    let row = files.allocs.get(session.allocation.id).await;
    let row = row.map_err(|_| UploadError::Unavailable)?;
    let registered = row.is_some_and(|row| row.state == AllocationState::Registered);
    if registered && !expired {
        return Ok(());
    }
    if !registered {
        let package = files.packages.get(session.package_id).await;
        if package.map_err(|_| UploadError::Unavailable)?.is_some() {
            inner.phase = Phase::Completed;
            inner.file = None;
            return Ok(());
        }
    }
    end_session(files, session, inner).await;
    Err(UploadError::NotFound)
}

/// End a session that has no package: close and delete the file, free the space.
async fn end_session(files: &Files, session: &Session, inner: &mut Inner) {
    inner.end();
    files.uploads.remove(session);
    discard_upload(files, &session.allocation).await;
}

/// `GET /backup/uploads/{id}`: how much is stored, for a client that resumes. While the
/// package is checked and after it is stored, everything is received; calling complete again
/// then returns the package.
pub(crate) async fn get_upload(
    Extension(state): Extension<Arc<BackupApiState>>,
    Extension(actor): Extension<AuthenticatedActor>,
    Path(id): Path<String>,
) -> Response {
    let call = match Call::new(state, actor) {
        Ok(call) => call,
        Err(response) => return response,
    };
    let answer = async {
        let session = call.session(&id)?;
        let mut inner = session.inner.lock().await;
        refresh(&call.files, &session, &mut inner).await?;
        match inner.phase {
            Phase::Refused(_) => Err(UploadError::NotFound),
            _ => Ok(upload_json(&session, &inner)),
        }
    };
    match answer.await {
        Ok(body) => (StatusCode::OK, Json(body)).into_response(),
        Err(error) => call.refuse(error, 0),
    }
}
