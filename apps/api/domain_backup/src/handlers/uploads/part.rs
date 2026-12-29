//! `PUT /backup/uploads/{id}/parts/{n}?sha256=<hex>`: one part of the file. It is read and
//! hashed before the session is locked, so a slow part never blocks another request, and it
//! counts only once it is synced to disk.

use std::io::{Seek, SeekFrom, Write};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Extension, Path, Query};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use domain_interface::AuthenticatedActor;
use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::session::{PartAction, PartDigest, PartRefusal, Phase, Progress, Session};
use super::{received, refresh, upload_json, Call, UploadError};
use crate::handlers::http::{BackupApiState, Files};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PartQuery {
    sha256: String,
}

impl PartQuery {
    fn digest(&self) -> Option<PartDigest> {
        hex::decode(&self.sha256).ok()?.try_into().ok()
    }
}

pub(crate) async fn part(
    Extension(state): Extension<Arc<BackupApiState>>,
    Extension(actor): Extension<AuthenticatedActor>,
    Path((id, n)): Path<(String, String)>,
    query: Result<Query<PartQuery>, QueryRejection>,
    body: Body,
) -> Response {
    let call = match Call::new(state, actor) {
        Ok(call) => call,
        Err(response) => return response,
    };
    let session = match call.session(&id) {
        Ok(session) => session,
        Err(error) => return call.refuse(error, 0),
    };
    let answer = async {
        let n: u64 = n.parse().map_err(|_| UploadError::Malformed)?;
        let Query(query) = query.map_err(|_| UploadError::Malformed)?;
        let declared = query.digest().ok_or(UploadError::Malformed)?;
        let bytes = read_part(&call, &session, n, body).await?;
        store_part(call.files.clone(), session.clone(), n, bytes, declared).await
    };
    match answer.await {
        Ok(body) => (StatusCode::OK, Json(body)).into_response(),
        Err(error) => call.refuse(error, received(&session)),
    }
}

/// The whole body in memory: at most the length this part must have.
async fn read_part(
    call: &Call,
    session: &Session,
    n: u64,
    body: Body,
) -> Result<Vec<u8>, UploadError> {
    let expected = Progress::part_len(session.total, n)
        .and_then(|len| usize::try_from(len).ok())
        .ok_or(UploadError::Part(PartRefusal::OutOfOrder))?;
    let config = call.state.config_enabled();
    let seconds = config
        .ok_or(UploadError::Unavailable)?
        .upload_timeout_secs();
    let read = async {
        let mut bytes = Vec::with_capacity(expected);
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| UploadError::Malformed)?;
            if bytes.len() + chunk.len() > expected {
                return Err(UploadError::Part(PartRefusal::LengthMismatch));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    };
    tokio::time::timeout(Duration::from_secs(seconds), read)
        .await
        .unwrap_or(Err(UploadError::Timeout))
}

/// Check and store a part that was read completely. It runs in its own task: a client that
/// disconnects now cannot leave a part that is written but not counted.
async fn store_part(
    files: Files,
    session: Arc<Session>,
    n: u64,
    bytes: Vec<u8>,
    declared: PartDigest,
) -> Result<serde_json::Value, UploadError> {
    let task = tokio::spawn(async move {
        let (bytes, digest) = blocking(move || {
            let digest: PartDigest = Sha256::digest(&bytes).into();
            (bytes, digest)
        })
        .await?;
        let mut inner = session.inner.lock().await;
        refresh(&files, &session, &mut inner).await?;
        if matches!(inner.phase, Phase::Refused(_)) {
            return Err(UploadError::NotFound);
        }
        let action = inner
            .progress
            .decide(n, bytes.len() as u64, &digest)
            .map_err(|refusal| match refusal {
                // A damaged repeat is a transport error, not a different file.
                PartRefusal::Conflict if digest != declared => UploadError::PartChecksum,
                refusal => UploadError::Part(refusal),
            })?;
        if digest != declared {
            return Err(UploadError::PartChecksum);
        }
        if let PartAction::Store { offset } = action {
            let file = inner.file.clone().ok_or(UploadError::Unavailable)?;
            let mut whole = inner.progress.running_digest();
            let whole = blocking(move || {
                whole.update(&bytes);
                let mut file = &*file;
                file.seek(SeekFrom::Start(offset))?;
                file.write_all(&bytes)?;
                file.sync_data()?;
                Ok::<_, std::io::Error>(whole)
            })
            .await?
            .map_err(|_| UploadError::Unavailable)?;
            inner.progress.record(digest, whole);
        }
        Ok(upload_json(&session, &inner))
    });
    task.await.unwrap_or(Err(UploadError::Unavailable))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, UploadError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| UploadError::Unavailable)
}
