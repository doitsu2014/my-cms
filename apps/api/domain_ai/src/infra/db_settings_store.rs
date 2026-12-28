use std::sync::Arc;

use async_trait::async_trait;
use domain_interface::AuthenticatedActor;
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, EntityTrait, Statement, TransactionTrait,
};
use secret_crypto::SealedSecret;

use crate::{
    domain::{
        error::AiError,
        provider::Provider,
        settings::{ProviderSettings, ProviderSettingsRecord},
    },
    entities::ai_provider_settings::{Entity, Model},
    ports::SettingsStore,
};

const SINGLETON_ID: i16 = 1;

/// PostgreSQL-backed singleton settings store.
#[derive(Debug, Clone)]
pub struct DbSettingsStore {
    db: Arc<DatabaseConnection>,
}

impl DbSettingsStore {
    pub fn new(db: Arc<DatabaseConnection>) -> Self {
        Self { db }
    }
}

fn record_from_model(model: Model) -> Result<ProviderSettingsRecord, AiError> {
    let provider = Provider::parse(&model.provider).ok_or(AiError::Internal)?;
    let credential = match (
        model.api_key_ciphertext,
        model.api_key_key_id,
        model.api_key_alg_version,
    ) {
        (None, None, None) => None,
        (Some(ciphertext_base64), Some(key_id), Some(alg_version)) => Some(SealedSecret {
            ciphertext_base64,
            key_id,
            alg_version: u16::try_from(alg_version).map_err(|_| AiError::Internal)?,
        }),
        _ => return Err(AiError::Internal),
    };
    Ok(ProviderSettingsRecord {
        settings: ProviderSettings {
            provider,
            endpoint_url: model.endpoint_url,
            model: model.model,
        },
        credential,
        credential_updated_at: model.api_key_updated_at,
        updated_at: model.updated_at,
        updated_by: model.updated_by,
    })
}

#[async_trait]
impl SettingsStore for DbSettingsStore {
    async fn get(&self) -> Result<Option<ProviderSettingsRecord>, AiError> {
        let model = Entity::find_by_id(SINGLETON_ID)
            .one(self.db.as_ref())
            .await
            .map_err(|_| AiError::Internal)?;
        model.map(record_from_model).transpose()
    }

    async fn save(
        &self,
        actor: &AuthenticatedActor,
        settings: &ProviderSettings,
        sealed_credential: Option<&SealedSecret>,
    ) -> Result<ProviderSettingsRecord, AiError> {
        let tx = self
            .db
            .as_ref()
            .begin()
            .await
            .map_err(|_| AiError::Internal)?;

        let result = match sealed_credential {
            Some(sealed) => {
                let alg_version =
                    i16::try_from(sealed.alg_version).map_err(|_| AiError::Internal)?;
                tx.execute(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    r#"INSERT INTO ai_provider_settings
                        (id, provider, endpoint_url, model, api_key_ciphertext, api_key_key_id,
                         api_key_alg_version, api_key_updated_at, updated_at, updated_by)
                       VALUES (1, $1, $2, $3, $4, $5, $6, now(), now(), $7)
                       ON CONFLICT (id) DO UPDATE SET
                         provider = EXCLUDED.provider,
                         endpoint_url = EXCLUDED.endpoint_url,
                         model = EXCLUDED.model,
                         api_key_ciphertext = EXCLUDED.api_key_ciphertext,
                         api_key_key_id = EXCLUDED.api_key_key_id,
                         api_key_alg_version = EXCLUDED.api_key_alg_version,
                         api_key_updated_at = now(),
                         updated_at = now(),
                         updated_by = EXCLUDED.updated_by"#,
                    [
                        settings.provider.as_str().into(),
                        settings.endpoint_url.clone().into(),
                        settings.model.clone().into(),
                        sealed.ciphertext_base64.clone().into(),
                        sealed.key_id.clone().into(),
                        alg_version.into(),
                        actor.user_id.clone().into(),
                    ],
                ))
                .await
                .map_err(|_| AiError::Internal)?;
                Ok(())
            }
            None => {
                // Profile-only save keeps the existing credential columns untouched.
                tx.execute(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    r#"INSERT INTO ai_provider_settings
                        (id, provider, endpoint_url, model, updated_at, updated_by)
                       VALUES (1, $1, $2, $3, now(), $4)
                       ON CONFLICT (id) DO UPDATE SET
                         provider = EXCLUDED.provider,
                         endpoint_url = EXCLUDED.endpoint_url,
                         model = EXCLUDED.model,
                         updated_at = now(),
                         updated_by = EXCLUDED.updated_by"#,
                    [
                        settings.provider.as_str().into(),
                        settings.endpoint_url.clone().into(),
                        settings.model.clone().into(),
                        actor.user_id.clone().into(),
                    ],
                ))
                .await
                .map_err(|_| AiError::Internal)?;
                Ok(())
            }
        };

        if let Err(error) = result {
            let _ = tx.rollback().await;
            return Err(error);
        }

        let saved = Entity::find_by_id(SINGLETON_ID)
            .one(&tx)
            .await
            .map_err(|_| AiError::Internal)?
            .ok_or(AiError::Internal)?;
        let record = record_from_model(saved)?;
        tx.commit().await.map_err(|_| AiError::Internal)?;
        Ok(record)
    }
}
