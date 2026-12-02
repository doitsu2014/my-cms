//! IF-05 `GET /backup/jobs/{id}/download` (R6): the encrypted ZIP of a succeeded backup, only
//! while its package is unexpired and the file's SHA-256 still equals the stored one. Every
//! other case is a 403 with no body bytes and a `download.denied` audit row; a malformed,
//! unknown or foreign job id is the same 404 as everywhere (AC24).

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Extension, Path};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use domain_interface::AuthenticatedActor;
use sha2::{Digest, Sha256};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::domain::clock::{Clock, SystemClock};
use crate::domain::error::{AppError, CoarseErrorCode};
use crate::domain::metrics::{MetricErrorCode, MetricOutcome};
use crate::domain::response::project_error;
use crate::domain::status::BackupJobStatus;
use crate::handlers::http::{store_error, BackupApiState};
use crate::handlers::support::{audit_attempt, audit_required, fail, unavailable, Audit};
use crate::ports::audit::{AuditEventKind, AuditOutcome};
use crate::ports::fixture_storage::StorageKey;

pub const DOWNLOAD_DENIED: &str = "DOWNLOAD_DENIED";
pub const PACKAGE_EXPIRED: &str = "PACKAGE_EXPIRED";
pub const CHECKSUM_MISMATCH: &str = "CHECKSUM_MISMATCH";

/// SHA-256 of the whole file, leaving the cursor at the start.
fn hash_file(file: &mut std::fs::File) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    file.seek(SeekFrom::Start(0))?;
    Ok(format!("{:x}", hasher.finalize()))
}

pub(crate) async fn download(
    Extension(state): Extension<Arc<BackupApiState>>,
    Extension(actor): Extension<AuthenticatedActor>,
    Path(job_id): Path<String>,
) -> Response {
    if let Some(error) = state.operational_error() {
        state.record_refusal(&error);
        return project_error(&error, &state.correlation_id()).into_response();
    }
    let correlation_id = state.correlation_id();
    let not_found = || {
        state.record_metric(MetricOutcome::Refused, MetricErrorCode::NotFound);
        project_error(&AppError::NotFound, &correlation_id).into_response()
    };
    let Ok(id) = Uuid::parse_str(&job_id) else {
        return not_found();
    };
    let row = match state.store.get(id).await {
        Ok(Some(row)) => row,
        Ok(None) => return not_found(),
        Err(error) => return store_error(error, &correlation_id),
    };
    if !state
        .policy()
        .is_some_and(|policy| policy.authorize_resource(&row.instance_id).is_ok())
    {
        return not_found();
    }
    let Some(files) = state.files.as_ref() else {
        return unavailable("STORE_UNAVAILABLE", &correlation_id);
    };
    let deny = |reason: &'static str| async {
        state.record_metric(MetricOutcome::Denied, MetricErrorCode::Forbidden);
        audit_attempt(
            &state,
            &actor,
            &correlation_id,
            Audit {
                kind: AuditEventKind::DownloadDenied,
                outcome: AuditOutcome::Denied,
                operation: "download",
                instance_id: &row.instance_id,
                source_instance_id: None,
                job_id: Some(row.id),
                package_id: row.package_id,
                reason: Some(reason),
            },
        )
        .await;
        fail(
            CoarseErrorCode::Forbidden,
            reason,
            "Download is not permitted for this backup job.",
            &correlation_id,
        )
    };
    let (true, BackupJobStatus::Succeeded, Some(package_id)) =
        (row.operation == "backup", row.status, row.package_id)
    else {
        return deny(DOWNLOAD_DENIED).await;
    };
    let package = match files.packages.get(package_id).await {
        Ok(Some(package)) => package,
        Ok(None) => return deny(DOWNLOAD_DENIED).await,
        Err(error) => return store_error(error, &correlation_id),
    };
    if package.is_expired(SystemClock.now()) {
        return deny(PACKAGE_EXPIRED).await;
    }
    let key = StorageKey::from_allocation_id(package.allocation_id);
    let Ok(mut file) = files.storage.open_file(&key).await else {
        return deny(DOWNLOAD_DENIED).await;
    };
    // Hashing 256 MiB blocks briefly; downloads are rare and admin-only.
    let hashed = tokio::task::spawn_blocking(move || hash_file(&mut file).map(|sha| (sha, file)))
        .await
        .ok()
        .and_then(Result::ok);
    let Some((sha, file)) = hashed else {
        return deny(DOWNLOAD_DENIED).await;
    };
    if sha != package.sha256 {
        return deny(CHECKSUM_MISMATCH).await;
    }
    if let Err(response) = audit_required(
        &state,
        &actor,
        &correlation_id,
        Audit {
            kind: AuditEventKind::DownloadGranted,
            outcome: AuditOutcome::Success,
            operation: "download",
            instance_id: &row.instance_id,
            source_instance_id: None,
            job_id: Some(row.id),
            package_id: Some(package.id),
            reason: None,
        },
    )
    .await
    {
        return response;
    }
    state.record_metric(MetricOutcome::Accepted, MetricErrorCode::None);
    let disposition = format!(
        "attachment; filename=\"backup-{}-{}.zip\"",
        row.instance_id, row.id
    );
    let mut response = Response::new(Body::from_stream(ReaderStream::new(
        tokio::fs::File::from_std(file),
    )));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from(package.bytes.max(0) as u64),
    );
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    response
}
