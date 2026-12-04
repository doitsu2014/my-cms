//! IF-08 `POST /backup/restore` (R9, R10, R14): accept a restore job.
//!
//! Needs a passed preflight of that package for that target, an unexpired package, the target
//! typed back as `confirm_target`, a target that is not production, and an idle instance (the
//! existing accept transaction enforces one active job per instance). Idempotent on
//! `Idempotency-Key`. Nothing is written to the target here: the worker does the restore.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::Extension;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use domain_interface::AuthenticatedActor;
use serde::Deserialize;

use crate::domain::clock::{Clock, SystemClock};
use crate::domain::error::CoarseErrorCode;
use crate::domain::idempotency::{validate_key, KeyError, RESTORE_OPERATION};
use crate::domain::metrics::{MetricErrorCode, MetricOutcome};
use crate::domain::response::project_create_error;
use crate::handlers::create_job::{
    AcceptContext, Accepted, CreateJobError, CreateJobHandler, CreateRequest,
};
use crate::handlers::http::{create_metric_error, create_response, json_rejection, BackupApiState};
use crate::handlers::support::{audit_required, fail, find_package, unavailable, Audit};
use crate::ports::audit::{AuditEventKind, AuditOutcome};
use crate::ports::package_store::PreflightStatus;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RestoreRequest {
    package_id: String,
    target_instance_id: String,
    confirm_target: Option<String>,
}

pub(crate) async fn restore(
    Extension(state): Extension<Arc<BackupApiState>>,
    Extension(actor): Extension<AuthenticatedActor>,
    headers: HeaderMap,
    body: Result<Json<RestoreRequest>, JsonRejection>,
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
    let (Some(config), Some(registry)) = (state.config_enabled(), state.registry()) else {
        return unavailable("STORE_UNAVAILABLE", &cid);
    };
    let refuse = |code: CoarseErrorCode, reason: &str, message: &str, metric: MetricErrorCode| {
        state.record_metric(MetricOutcome::Refused, metric);
        fail(code, reason, message, &cid)
    };
    let key = match validate_key(headers.get("Idempotency-Key").and_then(|v| v.to_str().ok())) {
        Ok(key) => key.to_owned(),
        Err(error) => {
            let error = match error {
                KeyError::Missing => CreateJobError::IdempotencyKeyRequired,
                KeyError::Invalid => CreateJobError::IdempotencyKeyInvalid,
            };
            state.record_metric(MetricOutcome::Refused, create_metric_error(error));
            return project_create_error(error, &cid).into_response();
        }
    };
    let row = match find_package(&state, &request.package_id, &cid).await {
        Ok(row) => row,
        Err(response) => return response,
    };
    let target = request.target_instance_id;
    let Some(instance) = registry.get(&target) else {
        return refuse(
            CoarseErrorCode::ValidationError,
            "INSTANCE_NOT_ALLOWED",
            "Request is invalid.",
            MetricErrorCode::ValidationError,
        );
    };
    if request.confirm_target.as_deref() != Some(target.as_str()) {
        return refuse(
            CoarseErrorCode::ValidationError,
            "CONFIRMATION_REQUIRED",
            "Type the target instance id to confirm.",
            MetricErrorCode::ValidationError,
        );
    }
    if !instance.capabilities.restore {
        state.record_metric(MetricOutcome::Denied, MetricErrorCode::Forbidden);
        return fail(
            CoarseErrorCode::Forbidden,
            "PRODUCTION_RESTORE_DISABLED",
            "Restore into this instance is disabled.",
            &cid,
        );
    }
    if row.is_expired(SystemClock.now()) {
        state.record_metric(MetricOutcome::Denied, MetricErrorCode::Forbidden);
        return fail(
            CoarseErrorCode::Forbidden,
            "PACKAGE_EXPIRED",
            "The package has expired.",
            &cid,
        );
    }
    if !row
        .preflight
        .as_ref()
        .is_some_and(|v| v.status == PreflightStatus::Passed && v.target == target)
    {
        return refuse(
            CoarseErrorCode::Conflict,
            "PREFLIGHT_REQUIRED",
            "A passed preflight for this package and target is required.",
            MetricErrorCode::Conflict,
        );
    }
    let source = row.manifest["source"]["instance_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if let Err(response) = audit_required(
        &state,
        &actor,
        &cid,
        Audit {
            kind: AuditEventKind::RestoreConfirmed,
            outcome: AuditOutcome::Success,
            operation: RESTORE_OPERATION,
            instance_id: &target,
            source_instance_id: Some(&source),
            job_id: None,
            package_id: Some(row.id),
            reason: None,
        },
    )
    .await
    {
        return response;
    }
    let handler = CreateJobHandler::new(
        state.conn.clone(),
        state.store.clone(),
        state.audit.clone(),
        Arc::new(SystemClock),
        config.bounds().retention_days(),
        state.runtime.as_ref().and_then(|r| r.epoch()).unwrap_or(0),
    );
    let accepted = handler
        .create(
            &AcceptContext {
                actor_sub: actor.user_id,
                correlation_id: cid.clone(),
            },
            CreateRequest {
                operation: RESTORE_OPERATION,
                instance_id: target,
                package_id: Some(row.id),
                source_instance_id: Some(source),
                idempotency_key: key,
            },
        )
        .await;
    match accepted {
        Ok(Accepted::Created(job)) => {
            state.record_metric(MetricOutcome::Accepted, MetricErrorCode::None);
            create_response(&state, job, StatusCode::ACCEPTED)
        }
        Ok(Accepted::Replayed(job)) => {
            let mut response = create_response(&state, job, StatusCode::OK);
            response.headers_mut().insert(
                "Idempotent-Replay",
                axum::http::HeaderValue::from_static("true"),
            );
            response
        }
        Err(error) => {
            state.record_metric(MetricOutcome::Refused, create_metric_error(error));
            project_create_error(error, &cid).into_response()
        }
    }
}
