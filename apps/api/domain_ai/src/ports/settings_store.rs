use async_trait::async_trait;
use domain_interface::AuthenticatedActor;
use secret_crypto::SealedSecret;

use crate::domain::{
    error::AiError,
    settings::{ProviderSettings, ProviderSettingsRecord},
};

/// Persistence seam for the singleton provider settings row.
#[async_trait]
pub trait SettingsStore: Send + Sync {
    /// Reads the singleton row, or `None` when it has not been seeded.
    async fn get(&self) -> Result<Option<ProviderSettingsRecord>, AiError>;

    /// Upserts the singleton row in one transaction. When `sealed_credential` is present the
    /// credential columns are replaced; otherwise the existing credential columns are kept.
    async fn save(
        &self,
        actor: &AuthenticatedActor,
        settings: &ProviderSettings,
        sealed_credential: Option<&SealedSecret>,
    ) -> Result<ProviderSettingsRecord, AiError>;
}
