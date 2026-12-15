//! OAuth error responses (`{"error": code}`) for the JSON endpoints.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

use crate::domain::error::OAuthError;

/// HTTP status for the error.
pub fn status(error: OAuthError) -> StatusCode {
    StatusCode::from_u16(error.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
}

impl IntoResponse for OAuthError {
    fn into_response(self) -> Response {
        if let Self::ServerError(context) = self {
            tracing::error!(context, "oauth server error");
        }
        (status(self), Json(json!({ "error": self.code() }))).into_response()
    }
}

/// 503 for every OAuth route when the configuration could not be built at router
/// construction (the gateway refuses to start before this in production).
pub fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "error": "server_error" })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_statuses_match_previous_tuples() {
        assert_eq!(status(OAuthError::InvalidGrant), StatusCode::BAD_REQUEST);
        assert_eq!(OAuthError::InvalidTarget.code(), "invalid_target");
        assert_eq!(
            status(OAuthError::TooManyRequests),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            status(OAuthError::ServerError("store")),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(OAuthError::ServerError("store").code(), "server_error");
    }
}
