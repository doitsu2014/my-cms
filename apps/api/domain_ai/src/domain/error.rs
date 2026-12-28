use std::fmt;

/// Safe, secret-free domain error. Messages never contain keys, ciphertext, draft text or raw
/// upstream provider bodies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiError {
    /// Request or configuration validation failed (400).
    Validation(&'static str),
    /// Suggestion request lacked explicit draft consent (403).
    DraftConsentRequired,
    /// Provider model or credential is not configured (409).
    NotConfigured,
    /// Stored ciphertext cannot be decrypted with the current key ring (409).
    CredentialUnreadable,
    /// Master key storage is unavailable (503).
    KeyUnavailable,
    /// Provider or normalization failure (502).
    ProviderError,
    /// Per-user sliding-window quota is exhausted (429).
    RateLimited { retry_after_seconds: u64 },
    /// Unexpected internal failure with a safe generic response.
    Internal,
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(message) => write!(f, "{message}"),
            Self::DraftConsentRequired => write!(f, "draft consent required"),
            Self::NotConfigured => write!(f, "AI provider not configured"),
            Self::CredentialUnreadable => write!(f, "stored AI credential unreadable"),
            Self::KeyUnavailable => write!(f, "AI encryption key unavailable"),
            Self::ProviderError => write!(f, "AI provider request failed"),
            Self::RateLimited {
                retry_after_seconds,
            } => write!(f, "rate limited; retry after {retry_after_seconds}s"),
            Self::Internal => write!(f, "internal AI service error"),
        }
    }
}

impl std::error::Error for AiError {}
