//! `DELETE /backup/uploads/{id}`, and the periodic end of sessions that nobody asks for.

use std::sync::Arc;

use axum::extract::{Extension, Path};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain_interface::AuthenticatedActor;

use super::session::{Phase, Session};
use super::{end_session, received, refresh, Call, UploadError};
use crate::handlers::http::{BackupApiState, Files};

pub(crate) async fn cancel(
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
    let task = tokio::spawn({
        let (files, session) = (call.files.clone(), session.clone());
        async move { cancel_session(&files, &session).await }
    });
    match task.await.unwrap_or(Err(UploadError::Unavailable)) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => call.refuse(error, received(&session)),
    }
}

async fn cancel_session(files: &Files, session: &Session) -> Result<(), UploadError> {
    let mut inner = session.inner.lock().await;
    refresh(files, session, &mut inner).await?;
    match inner.phase {
        Phase::Receiving => {
            end_session(files, session, &mut inner).await;
            Ok(())
        }
        Phase::Checking(_) => Err(UploadError::Busy),
        // A stored package is not cancelled; a refused one is already gone.
        Phase::Completed | Phase::Refused(_) | Phase::Ended => Err(UploadError::NotFound),
    }
}

/// Close every session that expired or lost its reservation, so that no file stays open until
/// its owner asks again. A session in use, or an unreadable ledger, waits for the next run.
pub(crate) async fn close_ended_sessions(files: &Files) {
    for session in files.uploads.all() {
        if let Ok(mut inner) = session.inner.try_lock() {
            let _ = refresh(files, &session, &mut inner).await;
        }
    }
}
