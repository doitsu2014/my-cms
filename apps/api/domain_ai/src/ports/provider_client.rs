use async_trait::async_trait;

use crate::domain::{error::AiError, provider::Provider};

/// Provider connection details. The API key is only ever placed in the provider auth header.
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderTarget {
    pub provider: Provider,
    pub endpoint_url: String,
    pub api_key: String,
}

impl std::fmt::Debug for ProviderTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderTarget")
            .field("provider", &self.provider)
            .field("endpoint_url", &self.endpoint_url)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

/// Minimal prompt input: model id plus the capped body context around the cursor.
#[derive(Clone, PartialEq, Eq)]
pub struct SuggestionPrompt {
    pub model: String,
    pub context_before: String,
    pub context_after: String,
}

impl std::fmt::Debug for SuggestionPrompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SuggestionPrompt")
            .field("model", &self.model)
            .field("context_before_chars", &self.context_before.chars().count())
            .field("context_after_chars", &self.context_after.chars().count())
            .finish()
    }
}

/// Server-side provider adapter seam.
#[async_trait]
pub trait ProviderClient: Send + Sync {
    /// Fetches sorted, deduplicated model identifiers from the provider endpoint.
    async fn list_models(&self, target: &ProviderTarget) -> Result<Vec<String>, AiError>;

    /// Requests one continuation sentence and returns the raw provider text (callers normalize).
    async fn suggest(
        &self,
        target: &ProviderTarget,
        prompt: &SuggestionPrompt,
    ) -> Result<String, AiError>;
}
