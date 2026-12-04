//! IF-06 `POST /backup/packages?target=<id>` (R7): upload a backup ZIP for a later restore.
//!
//! The raw ZIP is the request body. It is streamed into a new allocation (24 h expiry) with a
//! byte cap and an overall deadline, then structurally inspected (`zip_safety`: Stored entries
//! only, safe names, limits) before any key is used. Nothing from the ZIP is executed. A
//! rejected upload releases its allocation and leaves no package row.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Extension, Query};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Duration as ChronoDuration;
use domain_interface::AuthenticatedActor;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::domain::clock::{Clock, SystemClock};
use crate::domain::error::CoarseErrorCode;
use crate::domain::metrics::{MetricErrorCode, MetricOutcome};
use crate::handlers::http::{store_error, BackupApiState, Files};
use crate::handlers::support::{
    audit_attempt, audit_required, fail, package_json, unavailable, Audit,
};
use crate::package::{inspect, Limits};
use crate::ports::allocation_store::{Allocation, AllocationError, BudgetKind};
use crate::ports::audit::{AuditEventKind, AuditOutcome};
use crate::ports::fixture_storage::NewFile;
use crate::ports::package_store::{NewPackage, PackageKind};

/// How long an uploaded package stays usable (R13).
const UPLOAD_TTL: Duration = Duration::from_secs(24 * 3600);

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
    Ok((total, format!("{:x}", hasher.finalize())))
}

async fn release(files: &Files, allocation: &Allocation, version: i64) {
    let _ = files.allocs.release(allocation.id, version).await;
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

    let now = SystemClock.now();
    let expires = now + ChronoDuration::from_std(UPLOAD_TTL).unwrap_or(ChronoDuration::hours(24));
    let epoch = state.runtime.as_ref().and_then(|r| r.epoch()).unwrap_or(0);
    let allocation = match files.allocs.register(None, alloc_max, epoch, expires).await {
        Ok(allocation) => allocation,
        Err(AllocationError::BudgetExceeded(BudgetKind::PerAllocation | BudgetKind::Total)) => {
            return unavailable("ALLOCATION_LIMIT", &cid);
        }
        Err(_) => return unavailable("STORE_UNAVAILABLE", &cid),
    };
    let mut version = allocation.state_version;
    let NewFile { file, max_bytes } = match files.storage.create_file(&allocation.storage_key).await
    {
        Ok(new) => new,
        Err(_) => {
            release(files, &allocation, version).await;
            return unavailable("STORE_UNAVAILABLE", &cid);
        }
    };
    let deadline = Duration::from_secs(config.upload_timeout_secs());
    let received = tokio::time::timeout(deadline, receive(body, file, max_bytes)).await;
    let (bytes, sha256) = match received {
        Ok(Ok(done)) => done,
        failed => {
            release(files, &allocation, version).await;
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
    if files
        .allocs
        .mark_written_sized(allocation.id, version, bytes)
        .await
        .is_err()
    {
        release(files, &allocation, version).await;
        return unavailable("STORE_UNAVAILABLE", &cid);
    }
    version += 1;

    // Structure only: no key is used and nothing is decrypted at upload.
    let limits = Limits::for_budget(alloc_max, config.max_storage_objects());
    let inspected = match files.storage.open_file(&allocation.storage_key).await {
        Ok(file) => tokio::task::spawn_blocking(move || inspect(file, &limits))
            .await
            .ok(),
        Err(_) => None,
    };
    let inspected = match inspected {
        Some(Ok(inspected)) => inspected,
        Some(Err(reject)) => {
            release(files, &allocation, version).await;
            state.record_metric(MetricOutcome::Refused, MetricErrorCode::ValidationError);
            audit_attempt(
                &state,
                &actor,
                &cid,
                Audit {
                    kind: AuditEventKind::PreflightRejected,
                    outcome: AuditOutcome::Denied,
                    operation: "upload",
                    instance_id: &query.target,
                    source_instance_id: None,
                    job_id: None,
                    package_id: None,
                    reason: Some(reject.reason_code()),
                },
            )
            .await;
            return fail(
                CoarseErrorCode::Unprocessable,
                reject.reason_code(),
                "The package was rejected.",
                &cid,
            );
        }
        None => {
            release(files, &allocation, version).await;
            return unavailable("STORE_UNAVAILABLE", &cid);
        }
    };

    let package_id = Uuid::new_v4();
    let manifest = match serde_json::to_value(&inspected.manifest) {
        Ok(value) => value,
        Err(_) => {
            release(files, &allocation, version).await;
            return unavailable("STORE_UNAVAILABLE", &cid);
        }
    };
    let new = NewPackage {
        id: package_id,
        kind: PackageKind::Uploaded,
        instance_id: query.target.clone(),
        actor_sub: actor.user_id.clone(),
        job_id: None,
        allocation_id: allocation.id,
        sha256,
        bytes: i64::try_from(bytes).unwrap_or(i64::MAX),
        manifest,
        created_at: now,
        expires_at: allocation.expires_at,
    };
    if let Err(error) = files.packages.insert(new).await {
        release(files, &allocation, version).await;
        return store_error(error, &cid);
    }
    if let Err(response) = audit_required(
        &state,
        &actor,
        &cid,
        Audit {
            kind: AuditEventKind::PackageUploaded,
            outcome: AuditOutcome::Success,
            operation: "upload",
            instance_id: &query.target,
            source_instance_id: Some(&inspected.manifest.source.instance_id),
            job_id: None,
            package_id: Some(package_id),
            reason: None,
        },
    )
    .await
    {
        return response;
    }
    state.record_metric(MetricOutcome::Accepted, MetricErrorCode::None);
    match files.packages.get(package_id).await {
        Ok(Some(row)) => (
            StatusCode::CREATED,
            Json(json!({ "package": package_json(&row) })),
        )
            .into_response(),
        _ => unavailable("STORE_UNAVAILABLE", &cid),
    }
}
