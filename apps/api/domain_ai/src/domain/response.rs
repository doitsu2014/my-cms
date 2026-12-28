//! Pure response projection types. Axum conversion lives in the API layer.

use serde::{Deserialize, Serialize};

use crate::domain::error::AiError;

pub const ERROR_CODE_VALIDATION: &str = "AI_VALIDATION_ERROR";
pub const ERROR_CODE_CONSENT_REQUIRED: &str = "DRAFT_CONSENT_REQUIRED";
pub const ERROR_CODE_NOT_CONFIGURED: &str = "AI_NOT_CONFIGURED";
pub const ERROR_CODE_CREDENTIAL_UNREADABLE: &str = "AI_CREDENTIAL_UNREADABLE";
pub const ERROR_CODE_KEY_UNAVAILABLE: &str = "AI_KEY_UNAVAILABLE";
pub const ERROR_CODE_PROVIDER_ERROR: &str = "AI_PROVIDER_ERROR";
pub const ERROR_CODE_RATE_LIMITED: &str = "AI_RATE_LIMITED";

pub const MESSAGE_CONSENT_REQUIRED: &str =
    "Explicit consent is required before sending draft text to the AI provider.";
pub const MESSAGE_NOT_CONFIGURED: &str =
    "AI provider is not configured. Configure a model and API key in AI settings.";
pub const MESSAGE_CREDENTIAL_UNREADABLE: &str =
    "The stored AI credential cannot be read. Re-enter the provider API key in AI settings.";
pub const MESSAGE_KEY_UNAVAILABLE: &str =
    "The AI encryption key is unavailable. Check the server key configuration.";
pub const MESSAGE_PROVIDER_ERROR: &str = "The AI provider request failed. Try again later.";
pub const MESSAGE_INTERNAL: &str = "The AI service is temporarily unavailable.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    pub error_code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_seconds: Option<u64>,
}

/// HTTP-agnostic error projection: numeric status, body and optional `Retry-After` value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorResponse {
    pub status: u16,
    pub body: ErrorBody,
    pub retry_after: Option<String>,
}

impl ErrorResponse {
    pub fn from_ai_error(error: &AiError) -> Self {
        match error {
            AiError::Validation(message) => Self::plain(400, ERROR_CODE_VALIDATION, message),
            AiError::DraftConsentRequired => {
                Self::plain(403, ERROR_CODE_CONSENT_REQUIRED, MESSAGE_CONSENT_REQUIRED)
            }
            AiError::NotConfigured => {
                Self::plain(409, ERROR_CODE_NOT_CONFIGURED, MESSAGE_NOT_CONFIGURED)
            }
            AiError::CredentialUnreadable => Self::plain(
                409,
                ERROR_CODE_CREDENTIAL_UNREADABLE,
                MESSAGE_CREDENTIAL_UNREADABLE,
            ),
            AiError::KeyUnavailable => {
                Self::plain(503, ERROR_CODE_KEY_UNAVAILABLE, MESSAGE_KEY_UNAVAILABLE)
            }
            AiError::ProviderError => {
                Self::plain(502, ERROR_CODE_PROVIDER_ERROR, MESSAGE_PROVIDER_ERROR)
            }
            AiError::Internal => Self::plain(500, ERROR_CODE_PROVIDER_ERROR, MESSAGE_INTERNAL),
            AiError::RateLimited {
                retry_after_seconds,
            } => Self {
                status: 429,
                body: ErrorBody {
                    error_code: ERROR_CODE_RATE_LIMITED.to_owned(),
                    message: format!(
                        "Too many AI suggestion requests. Try again in {retry_after_seconds} seconds."
                    ),
                    retry_after_seconds: Some(*retry_after_seconds),
                },
                retry_after: Some(retry_after_seconds.to_string()),
            },
        }
    }

    fn plain(status: u16, code: &str, message: &str) -> Self {
        Self {
            status,
            body: ErrorBody {
                error_code: code.to_owned(),
                message: message.to_owned(),
                retry_after_seconds: None,
            },
            retry_after: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsResponse {
    pub models: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestionResponse {
    pub suggestion: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_projection_maps_statuses_codes_and_retry_after() {
        let cases = [
            (AiError::Validation("bad input"), 400, ERROR_CODE_VALIDATION),
            (
                AiError::DraftConsentRequired,
                403,
                ERROR_CODE_CONSENT_REQUIRED,
            ),
            (AiError::NotConfigured, 409, ERROR_CODE_NOT_CONFIGURED),
            (
                AiError::CredentialUnreadable,
                409,
                ERROR_CODE_CREDENTIAL_UNREADABLE,
            ),
            (AiError::KeyUnavailable, 503, ERROR_CODE_KEY_UNAVAILABLE),
            (AiError::ProviderError, 502, ERROR_CODE_PROVIDER_ERROR),
        ];
        for (error, status, code) in cases {
            let response = ErrorResponse::from_ai_error(&error);
            assert_eq!(response.status, status, "{error:?}");
            assert_eq!(response.body.error_code, code, "{error:?}");
            assert!(!response.body.message.is_empty());
            assert!(response.body.retry_after_seconds.is_none());
            assert!(response.retry_after.is_none());
        }
    }

    #[test]
    fn rate_limit_projection_contains_exact_message_and_retry_header() {
        let response = ErrorResponse::from_ai_error(&AiError::RateLimited {
            retry_after_seconds: 17,
        });
        assert_eq!(response.status, 429);
        assert_eq!(response.body.error_code, ERROR_CODE_RATE_LIMITED);
        assert_eq!(
            response.body.message,
            "Too many AI suggestion requests. Try again in 17 seconds."
        );
        assert_eq!(response.body.retry_after_seconds, Some(17));
        assert_eq!(response.retry_after.as_deref(), Some("17"));
    }

    #[test]
    fn consent_message_is_exact() {
        let response = ErrorResponse::from_ai_error(&AiError::DraftConsentRequired);
        assert_eq!(
            response.body.message,
            "Explicit consent is required before sending draft text to the AI provider."
        );
    }
}
