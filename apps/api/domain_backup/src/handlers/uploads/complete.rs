//! `POST /backup/uploads/{id}/complete`: check the ZIP and store the package. One task does it;
//! a lost connection does not stop it, and every repeated call gets its result.

use std::sync::Arc;

use axum::extract::{Extension, Path};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use domain_interface::AuthenticatedActor;
use serde_json::json;
use tokio::sync::watch;

use super::session::{Phase, Session};
use super::{received, refresh, Call, UploadError};
use crate::domain::metrics::{MetricErrorCode, MetricOutcome};
use crate::handlers::http::BackupApiState;
use crate::handlers::packages::finish::{
    discard_upload, finish_upload, FinishError, ReceivedUpload,
};
use crate::handlers::support::package_json;
use crate::ports::package_store::PackageRow;

type CheckOutcome = Result<PackageRow, FinishError>;
/// `None` until the check has ended.
pub(crate) type CheckResult = watch::Receiver<Option<CheckOutcome>>;

pub(crate) async fn complete(
    Extension(state): Extension<Arc<BackupApiState>>,
    Extension(actor): Extension<AuthenticatedActor>,
    Path(id): Path<String>,
) -> Response {
    let call = match Call::new(state, actor) {
        Ok(call) => call,
        Err(response) => return response,
    };
    let session = match call.session(&id) {
        Ok(session) => session,
        Err(error) => return call.refuse(error, 0),
    };
    match complete_session(&call, &session).await {
        Ok((status, row)) => {
            (status, Json(json!({ "package": package_json(&row) }))).into_response()
        }
        Err(error) => call.refuse(error, received(&session)),
    }
}

/// 201 for the call whose check stored the package, 200 for every repeated call.
async fn complete_session(
    call: &Call,
    session: &Arc<Session>,
) -> Result<(StatusCode, PackageRow), UploadError> {
    let (status, mut check) = {
        let mut inner = session.inner.lock().await;
        refresh(&call.files, session, &mut inner).await?;
        match &inner.phase {
            Phase::Completed => {
                let row = call.files.packages.get(session.package_id).await;
                let row = row.map_err(|_| UploadError::Unavailable)?;
                return row
                    .map(|row| (StatusCode::OK, row))
                    .ok_or(UploadError::NotFound);
            }
            Phase::Refused(reason) => {
                return Err(UploadError::Finish(FinishError::Rejected(reason)))
            }
            Phase::Ended => return Err(UploadError::NotFound),
            Phase::Checking(check) => (StatusCode::OK, check.clone()),
            Phase::Receiving if !inner.progress.is_complete() => {
                return Err(UploadError::Incomplete)
            }
            Phase::Receiving => {
                let upload = session.received_upload(&inner.progress);
                let check = start_check(call.clone(), session.clone(), upload);
                // No part is missing, so nothing is written any more.
                inner.file = None;
                inner.phase = Phase::Checking(check.clone());
                (StatusCode::CREATED, check)
            }
        }
    };
    let outcome = match check.wait_for(Option::is_some).await {
        Ok(outcome) => outcome.clone(),
        Err(_) => None,
    };
    outcome
        .unwrap_or(Err(FinishError::StoreUnavailable))
        .map(|row| (status, row))
        .map_err(UploadError::Finish)
}

fn start_check(call: Call, session: Arc<Session>, upload: ReceivedUpload) -> CheckResult {
    let (sender, receiver) = watch::channel(None);
    tokio::spawn(async move {
        // A second task, so that a panic becomes an error here instead of a session that is
        // being checked for ever.
        let check = tokio::spawn({
            let call = call.clone();
            async move { check_upload(&call, &upload).await }
        });
        let outcome = check.await.unwrap_or(Err(FinishError::StoreUnavailable));
        let outcome = settle(&call, &session, outcome).await;
        sender.send_replace(Some(outcome));
    });
    receiver
}

async fn check_upload(call: &Call, upload: &ReceivedUpload) -> CheckOutcome {
    let config = call.state.config_enabled();
    finish_upload(
        &call.state,
        &call.files,
        config.ok_or(FinishError::StoreUnavailable)?,
        &call.actor,
        &call.correlation_id,
        upload,
    )
    .await
}

/// Move the session out of `Checking`, before any caller sees the outcome.
async fn settle(call: &Call, session: &Session, outcome: CheckOutcome) -> CheckOutcome {
    let mut inner = session.inner.lock().await;
    match outcome {
        Ok(_) => {
            inner.phase = Phase::Completed;
            call.state
                .record_metric(MetricOutcome::Accepted, MetricErrorCode::None);
        }
        Err(FinishError::Rejected(reason)) => {
            // The session stays until it expires, so that a repeated call gets the same reason.
            inner.phase = Phase::Refused(reason);
            discard_upload(&call.files, &session.allocation).await;
        }
        Err(_) => {
            // All parts are still there, so the next call can repeat the check. The package may
            // be stored after all: by this check, if only its answer was lost, or by an earlier.
            inner.phase = Phase::Receiving;
            let known = refresh(&call.files, session, &mut inner).await;
            if known.is_ok() && matches!(inner.phase, Phase::Completed) {
                if let Ok(Some(row)) = call.files.packages.get(session.package_id).await {
                    return Ok(row);
                }
            }
        }
    }
    outcome
}
