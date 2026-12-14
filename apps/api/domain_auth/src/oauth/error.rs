//! OAuth error responses (`{"error": code}`) for the JSON endpoints.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

/// An RFC 6749 / 7591 error. `ServerError` carries a static context string that is
/// logged (never a secret value) when the response is produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthError {
    InvalidRequest,
    InvalidClient,
    InvalidGrant,
    InvalidTarget,
    InvalidScope,
    InvalidRedirectUri,
    InvalidClientMetadata,
    UnsupportedGrantType,
    UnsupportedResponseType,
    AccessDenied,
    TooManyRequests,
    ServerError(&'static str),
}

impl OAuthError {
    /// The `error` code sent to the client.
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::InvalidClient => "invalid_client",
            Self::InvalidGrant => "invalid_grant",
            Self::InvalidTarget => "invalid_target",
            Self::InvalidScope => "invalid_scope",
            Self::InvalidRedirectUri => "invalid_redirect_uri",
            Self::InvalidClientMetadata => "invalid_client_metadata",
            Self::UnsupportedGrantType => "unsupported_grant_type",
            Self::UnsupportedResponseType => "unsupported_response_type",
            Self::AccessDenied => "access_denied",
            Self::TooManyRequests => "too_many_requests",
            Self::ServerError(_) => "server_error",
        }
    }

    /// HTTP status for the error.
    pub fn status(self) -> StatusCode {
        match self {
            Self::AccessDenied => StatusCode::FORBIDDEN,
            Self::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
            Self::ServerError(_) => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::BAD_REQUEST,
        }
    }
}

impl IntoResponse for OAuthError {
    fn into_response(self) -> Response {
        if let Self::ServerError(context) = self {
            tracing::error!(context, "oauth server error");
        }
        (self.status(), Json(json!({ "error": self.code() }))).into_response()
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
        assert_eq!(OAuthError::InvalidGrant.status(), StatusCode::BAD_REQUEST);
        assert_eq!(OAuthError::InvalidTarget.code(), "invalid_target");
        assert_eq!(OAuthError::TooManyRequests.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            OAuthError::ServerError("store").status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(OAuthError::ServerError("store").code(), "server_error");
    }
}
