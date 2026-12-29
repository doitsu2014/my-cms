//! IF-07 `POST /backup/preflight` (R8): is this package safe to restore into this target?
//!
//! Synchronous and read-only. The file's SHA-256 must match the stored one, the manifest tag must
//! verify and every component must decrypt and match its checksums (the plaintext is discarded);
//! then the restore adapter compares versions and reads the target's current counts. The verdict
//! is stored on the package for that target and a rejected verdict is a normal 200 body.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use domain_interface::AuthenticatedActor;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;

use crate::domain::clock::{Clock, SystemClock};
use crate::domain::error::CoarseErrorCode;
use crate::domain::metrics::{MetricErrorCode, MetricOutcome};
use crate::handlers::http::{json_rejection, store_error, BackupApiState, Files};
use crate::handlers::support::{audit_required, fail, find_package, unavailable, Audit};
use crate::package::{open_package, Limits};
use crate::ports::audit::{AuditEventKind, AuditOutcome};
use crate::ports::fixture_storage::StorageKey;
use crate::ports::package_store::{PackageRow, PreflightStatus, PreflightVerdict};
use crate::ports::restore::RestoreError;

pub const CHECKSUM_MISMATCH: &str = "CHECKSUM_MISMATCH";
const SIGN_OUT_WARNING: &str = "All users will be signed out and must re-enrol MFA.";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreflightRequest {
    package_id: String,
    target_instance_id: String,
}

/// Hash, tag and decryption checks on the stored file (blocking I/O). `Err` is a reason code.
fn verify_file(
    mut file: std::fs::File,
    sha256: &str,
    files: &Files,
    limits: Limits,
) -> Result<(), &'static str> {
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|_| "IO_ERROR")?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    if hex::encode(hasher.finalize()) != sha256 {
        return Err(CHECKSUM_MISMATCH);
    }
    std::io::Seek::rewind(&mut file).map_err(|_| "IO_ERROR")?;
    let mut opened =
        open_package(file, files.keys.opening_keys(), &limits).map_err(|e| e.reason_code())?;
    opened.verify_all().map_err(|e| e.reason_code())
}

/// Component sizes as the UI shows them: database, auth and all storage parts together.
fn component_sizes(manifest: &Value) -> Value {
    let sum = |wanted: &dyn Fn(&str) -> bool| -> u64 {
        manifest["components"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["name"].as_str().is_some_and(wanted))
            .filter_map(|c| c["bytes"].as_u64())
            .sum()
    };
    json!([
        {"name": "database", "bytes": sum(&|n| n == "database")},
        {"name": "auth", "bytes": sum(&|n| n == "auth")},
        {"name": "storage", "bytes": sum(&|n| n.starts_with("storage"))},
    ])
}

fn warnings(row: &PackageRow, target: &str) -> Vec<String> {
    let mut out = vec![SIGN_OUT_WARNING.to_owned()];
    if row.manifest["source"]["instance_id"].as_str() != Some(target) {
        out.push("The package comes from a different instance.".to_owned());
    }
    let flagged = row.manifest["flagged_objects"]
        .as_array()
        .map_or(0, Vec::len);
    if flagged > 0 {
        out.push(format!(
            "{flagged} storage object(s) changed during the backup and are not in this package."
        ));
    }
    out
}

pub(crate) async fn preflight(
    Extension(state): Extension<Arc<BackupApiState>>,
    Extension(actor): Extension<AuthenticatedActor>,
    body: Result<Json<PreflightRequest>, JsonRejection>,
) -> Response {
    if let Some(error) = state.operational_error() {
        state.record_refusal(&error);
        return crate::domain::response::project_error(&error, &state.correlation_id())
            .into_response();
    }
    let cid = state.correlation_id();
    let Json(request) = match body {
        Ok(body) => body,
        Err(error) => return json_rejection(&cid, error).await,
    };
    let (Some(config), Some(files), Some(policy)) =
        (state.config_enabled(), state.files.as_ref(), state.policy())
    else {
        return unavailable("STORE_UNAVAILABLE", &cid);
    };
    let row = match find_package(&state, &request.package_id, &cid).await {
        Ok(row) => row,
        Err(response) => return response,
    };
    let target = request.target_instance_id;
    let Some(target_label) = policy.instance_label(&target).map(str::to_owned) else {
        state.record_metric(MetricOutcome::Refused, MetricErrorCode::ValidationError);
        return fail(
            CoarseErrorCode::ValidationError,
            "INSTANCE_NOT_ALLOWED",
            "Request is invalid.",
            &cid,
        );
    };
    if row.is_expired(SystemClock.now()) {
        state.record_metric(MetricOutcome::Denied, MetricErrorCode::Forbidden);
        return fail(
            CoarseErrorCode::Forbidden,
            "PACKAGE_EXPIRED",
            "The package has expired.",
            &cid,
        );
    }
    let source_id = row.manifest["source"]["instance_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    // Verification first; the target is only read once the package itself is sound.
    let limits = Limits::for_budget(
        config.bounds().alloc_max_bytes(),
        config.max_storage_objects(),
    );
    let key = StorageKey::from_allocation_id(row.allocation_id);
    let verified = match files.storage.open_file(&key).await {
        Ok(file) => {
            let sha = row.sha256.clone();
            let owned = files.clone();
            tokio::task::spawn_blocking(move || verify_file(file, &sha, &owned, limits))
                .await
                .unwrap_or(Err("IO_ERROR"))
        }
        Err(_) => Err("PACKAGE_MISSING"),
    };
    let (status, reason, report) = match verified {
        Err(reason) => (PreflightStatus::Rejected, Some(reason.to_owned()), None),
        Ok(()) => match files.restore.preflight(&target, &row.manifest).await {
            Ok(outcome) => {
                let report = json!({
                    "source": row.manifest["source"],
                    "target": {
                        "instance_id": target,
                        "label": target_label,
                        "environment": policy.environment(&target),
                    },
                    "created_at": row.manifest["created_at"],
                    "components": component_sizes(&row.manifest),
                    "current_counts": outcome.report["current_counts"],
                    "incoming_counts": row.manifest["counts"],
                    "warnings": warnings(&row, &target),
                });
                let status = if outcome.passed {
                    PreflightStatus::Passed
                } else {
                    PreflightStatus::Rejected
                };
                (status, outcome.reason_code, Some(report))
            }
            Err(RestoreError::Unavailable) | Err(_) => {
                return unavailable("TARGET_UNAVAILABLE", &cid);
            }
        },
    };
    let passed = status == PreflightStatus::Passed;
    let verdict = PreflightVerdict {
        status,
        target: target.clone(),
        reason_code: reason.clone(),
        report: report.clone(),
    };
    if let Err(error) = files.packages.set_preflight(row.id, verdict).await {
        return store_error(error, &cid);
    }
    if let Err(response) = audit_required(
        &state,
        &actor,
        &cid,
        Audit {
            kind: if passed {
                AuditEventKind::PreflightPassed
            } else {
                AuditEventKind::PreflightRejected
            },
            outcome: if passed {
                AuditOutcome::Success
            } else {
                AuditOutcome::Denied
            },
            operation: "preflight",
            instance_id: &target,
            source_instance_id: Some(&source_id),
            job_id: None,
            package_id: Some(row.id),
            reason: reason.as_deref(),
        },
    )
    .await
    {
        return response;
    }
    state.record_metric(MetricOutcome::Accepted, MetricErrorCode::None);
    (
        StatusCode::OK,
        Json(json!({
            "verdict": if passed { "passed" } else { "rejected" },
            "reason_code": reason,
            "report": report,
        })),
    )
        .into_response()
}
