//! OAuth errors (RFC 6749 / 7591 codes). The HTTP rendering lives in `api/oauth/error.rs`.

/// An RFC 6749 / 7591 error. `ServerError` carries a static context string that is
/// logged (never a secret value) when the response is produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthError {
    InvalidRequest,
    InvalidGrant,
    InvalidTarget,
    InvalidRedirectUri,
    InvalidClientMetadata,
    UnsupportedGrantType,
    TooManyRequests,
    ServerError(&'static str),
}

impl OAuthError {
    /// The `error` code sent to the client.
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::InvalidGrant => "invalid_grant",
            Self::InvalidTarget => "invalid_target",
            Self::InvalidRedirectUri => "invalid_redirect_uri",
            Self::InvalidClientMetadata => "invalid_client_metadata",
            Self::UnsupportedGrantType => "unsupported_grant_type",
            Self::TooManyRequests => "too_many_requests",
            Self::ServerError(_) => "server_error",
        }
    }

    /// HTTP status code for the error.
    pub fn status_code(self) -> u16 {
        match self {
            Self::TooManyRequests => 429,
            Self::ServerError(_) => 500,
            _ => 400,
        }
    }
}
