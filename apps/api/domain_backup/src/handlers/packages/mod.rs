//! IF-06 `POST /backup/packages?target=<id>` (R7): upload a backup ZIP for a later restore.
//!
//! The raw ZIP is the request body. It is streamed into a new allocation with a byte cap and an
//! overall deadline, then structurally inspected (`zip_safety`: Stored entries only, safe names,
//! limits) before any key is used. Nothing from the ZIP is executed. A failed upload frees its
//! allocation at once and leaves no package row; one whose connection was cut is freed when the
//! allocation expires. `finish` holds the last part, shared with uploads in parts.

pub(crate) mod finish;

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Extension, Query};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use domain_interface::AuthenticatedActor;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use self::finish::{discard_upload, finish_upload, ReceivedUpload, UNFINISHED_UPLOAD_TTL};
use crate::domain::clock::{Clock, SystemClock};
use crate::domain::error::CoarseErrorCode;
use crate::domain::metrics::{MetricErrorCode, MetricOutcome};
use crate::handlers::http::BackupApiState;
use crate::handlers::support::{fail, package_json, unavailable};
use crate::ports::allocation_store::{AllocationError, BudgetKind};
use crate::ports::fixture_storage::NewFile;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UploadQuery {
    target: String,
}

fn is_zip(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/zip"))
}

enum Receive {
    TooLarge,
    Unreadable,
    Io,
}

/// Stream the body into `file`, hashing as it goes. Returns the byte count and SHA-256.
async fn receive(
    body: Body,
    file: std::fs::File,
    max_bytes: u64,
) -> Result<(u64, String), Receive> {
    let mut out = tokio::fs::File::from_std(file);
    let mut stream = body.into_data_stream();
    let mut hasher = Sha256::new();
    let mut total = 0_u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| Receive::Unreadable)?;
        total += chunk.len() as u64;
        if total > max_bytes {
            return Err(Receive::TooLarge);
        }
        hasher.update(&chunk);
        out.write_all(&chunk).await.map_err(|_| Receive::Io)?;
    }
    out.flush().await.map_err(|_| Receive::Io)?;
    out.sync_all().await.map_err(|_| Receive::Io)?;
    Ok((total, hex::encode(hasher.finalize())))
}

pub(crate) async fn upload(
    Extension(state): Extension<Arc<BackupApiState>>,
    Extension(actor): Extension<AuthenticatedActor>,
    query: Result<Query<UploadQuery>, QueryRejection>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Some(error) = state.operational_error() {
        state.record_refusal(&error);
        return crate::domain::response::project_error(&error, &state.correlation_id())
            .into_response();
    }
    let cid = state.correlation_id();
    let (Some(config), Some(files)) = (state.config_enabled(), state.files.as_ref()) else {
        return unavailable("STORE_UNAVAILABLE", &cid);
    };
    let refuse = |code: CoarseErrorCode, reason: &str, message: &str, error: MetricErrorCode| {
        state.record_metric(MetricOutcome::Refused, error);
        fail(code, reason, message, &cid)
    };
    let Ok(Query(query)) = query else {
        return refuse(
            CoarseErrorCode::ValidationError,
            "MALFORMED_REQUEST",
            "Request is invalid.",
            MetricErrorCode::ValidationError,
        );
    };
    if !config.instance_ids().contains(&query.target) {
        return refuse(
            CoarseErrorCode::ValidationError,
            "INSTANCE_NOT_ALLOWED",
            "Request is invalid.",
            MetricErrorCode::ValidationError,
        );
    }
    if !is_zip(&headers) {
        return refuse(
            CoarseErrorCode::UnsupportedMediaType,
            "UNSUPPORTED_MEDIA_TYPE",
            "Content-Type must be application/zip.",
            MetricErrorCode::UnsupportedMediaType,
        );
    }
    let alloc_max = config.bounds().alloc_max_bytes();
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .is_some_and(|n| n > alloc_max)
    {
        return refuse(
            CoarseErrorCode::PayloadTooLarge,
            "PAYLOAD_TOO_LARGE",
            "Request body is too large.",
            MetricErrorCode::PayloadTooLarge,
        );
    }

    let expires = SystemClock.now() + UNFINISHED_UPLOAD_TTL;
    let epoch = state.runtime.as_ref().and_then(|r| r.epoch()).unwrap_or(0);
    let allocation = match files.allocs.register(None, alloc_max, epoch, expires).await {
        Ok(allocation) => allocation,
        Err(AllocationError::BudgetExceeded(BudgetKind::PerAllocation | BudgetKind::Total)) => {
            return unavailable("ALLOCATION_LIMIT", &cid);
        }
        Err(_) => return unavailable("STORE_UNAVAILABLE", &cid),
    };
    let NewFile { file, max_bytes } = match files.storage.create_file(&allocation.storage_key).await
    {
        Ok(new) => new,
        Err(_) => {
            discard_upload(files, &allocation).await;
            return unavailable("STORE_UNAVAILABLE", &cid);
        }
    };
    let deadline = Duration::from_secs(config.upload_timeout_secs());
    let received = tokio::time::timeout(deadline, receive(body, file, max_bytes)).await;
    let (bytes, sha256) = match received {
        Ok(Ok(done)) => done,
        failed => {
            discard_upload(files, &allocation).await;
            return match failed {
                Err(_) => refuse(
                    CoarseErrorCode::RequestTimeout,
                    "REQUEST_TIMEOUT",
                    "The upload took too long.",
                    MetricErrorCode::ValidationError,
                ),
                Ok(Err(Receive::TooLarge)) => refuse(
                    CoarseErrorCode::PayloadTooLarge,
                    "PAYLOAD_TOO_LARGE",
                    "Request body is too large.",
                    MetricErrorCode::PayloadTooLarge,
                ),
                Ok(Err(Receive::Unreadable)) => refuse(
                    CoarseErrorCode::ValidationError,
                    "MALFORMED_REQUEST",
                    "Request is invalid.",
                    MetricErrorCode::ValidationError,
                ),
                _ => unavailable("STORE_UNAVAILABLE", &cid),
            };
        }
    };
    let upload = ReceivedUpload {
        package_id: Uuid::new_v4(),
        target: query.target,
        allocation,
        sha256,
        bytes,
    };
    match finish_upload(&state, files, config, &actor, &cid, &upload).await {
        Ok(row) => {
            state.record_metric(MetricOutcome::Accepted, MetricErrorCode::None);
            (
                StatusCode::CREATED,
                Json(json!({ "package": package_json(&row) })),
            )
                .into_response()
        }
        Err(error) => {
            discard_upload(files, &upload.allocation).await;
            error.into_response(&state, &cid)
        }
    }
}
