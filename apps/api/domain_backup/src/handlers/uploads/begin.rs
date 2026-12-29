//! `POST /backup/uploads`: reserve the exact size and open a session. A new session ends the
//! caller's old one, so a reloaded page never waits for the space it held itself.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use domain_interface::AuthenticatedActor;
use serde::Deserialize;

use super::session::{Phase, Session};
use super::{end_session, refresh, upload_json, Call, UploadError};
use crate::domain::clock::{Clock, SystemClock};
use crate::handlers::http::{json_rejection, BackupApiState};
use crate::handlers::packages::finish::{discard_upload, UNFINISHED_UPLOAD_TTL};
use crate::ports::allocation_store::{AllocationError, BudgetKind};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BeginRequest {
    target_instance_id: String,
    bytes: u64,
}

pub(crate) async fn begin(
    Extension(state): Extension<Arc<BackupApiState>>,
    Extension(actor): Extension<AuthenticatedActor>,
    body: Result<Json<BeginRequest>, JsonRejection>,
) -> Response {
    let call = match Call::new(state, actor) {
        Ok(call) => call,
        Err(response) => return response,
    };
    let request = match body {
        Ok(Json(request)) => request,
        Err(error) => return json_rejection(&call.correlation_id, error).await,
    };
    // Checked before anything changes: a bad request must not end a running upload.
    if let Err(error) = validate(&call, &request) {
        return call.refuse(error, 0);
    }
    // In its own task, so that a cut connection cannot stop between the old and the new session.
    let task = tokio::spawn({
        let call = call.clone();
        async move { open_session(&call, request).await }
    });
    match task.await.unwrap_or(Err(UploadError::Unavailable)) {
        Ok(body) => (StatusCode::CREATED, Json(body)).into_response(),
        Err(error) => call.refuse(error, 0),
    }
}

fn validate(call: &Call, request: &BeginRequest) -> Result<(), UploadError> {
    let config = call.state.config_enabled();
    let config = config.ok_or(UploadError::Unavailable)?;
    if !config.instance_ids().contains(&request.target_instance_id) {
        return Err(UploadError::TargetNotAllowed);
    }
    if request.bytes == 0 {
        return Err(UploadError::Empty);
    }
    if request.bytes > config.bounds().alloc_max_bytes() {
        return Err(UploadError::TooLarge);
    }
    Ok(())
}

async fn open_session(
    call: &Call,
    request: BeginRequest,
) -> Result<serde_json::Value, UploadError> {
    let files = &call.files;
    let owner = &call.actor.user_id;
    let gate = files.uploads.gate(owner);
    let _turn = gate.lock().await;
    if let Some(old) = files.uploads.current(owner) {
        let mut inner = old.inner.lock().await;
        match refresh(files, &old, &mut inner).await {
            Ok(()) | Err(UploadError::NotFound) => {}
            Err(error) => return Err(error),
        }
        match inner.phase {
            Phase::Checking(_) => return Err(UploadError::Busy),
            // Its space must be free before the new reservation asks for it.
            Phase::Receiving => end_session(files, &old, &mut inner).await,
            // A finished package stays for its 24 hours; only the session is forgotten.
            Phase::Completed | Phase::Refused(_) | Phase::Ended => files.uploads.remove(&old),
        }
    }
    let epoch = call.state.runtime.as_ref().and_then(|r| r.epoch());
    let expires = SystemClock.now() + UNFINISHED_UPLOAD_TTL;
    let allocation = files
        .allocs
        .register(None, request.bytes, epoch.unwrap_or(0), expires)
        .await
        .map_err(|error| match error {
            AllocationError::BudgetExceeded(BudgetKind::Total) => UploadError::NoSpace,
            AllocationError::BudgetExceeded(BudgetKind::PerAllocation) => UploadError::TooLarge,
            _ => UploadError::Unavailable,
        })?;
    let file = match files.storage.create_file(&allocation.storage_key).await {
        Ok(new) => new.file,
        Err(_) => {
            discard_upload(files, &allocation).await;
            return Err(UploadError::Unavailable);
        }
    };
    let session = Session::new(owner.clone(), request.target_instance_id, allocation, file);
    let session = Arc::new(session);
    let body = upload_json(&session, &*session.inner.lock().await);
    files.uploads.insert(session);
    Ok(body)
}
