//! Operator credential rotation: re-encrypt stored provider API keys under the active key.

use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, EntityTrait, Statement, TransactionTrait,
};
use secret_crypto::{KeyRing, SealedSecret};

use crate::{domain::settings::AI_PROVIDER_KEY_CONTEXT, entities::ai_provider_settings::Entity};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RotationReport {
    pub rotated: usize,
    pub skipped: usize,
    pub failed: usize,
}

impl RotationReport {
    /// Secret-free summary printed by the operator CLI.
    pub fn summary(&self) -> String {
        format!(
            "rotated={} skipped={} failed={}",
            self.rotated, self.skipped, self.failed
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RotateCredentialsError {
    #[error("database unavailable")]
    DatabaseUnavailable,
    #[error("stored credential unreadable")]
    CredentialUnreadable,
}

/// Decrypts each encrypted settings row with its matching key (active or previous) and
/// re-seals it under the active key in one transaction. Already-active rows are verified and
/// skipped. Any failure rolls back all rows; no plaintext is ever persisted or logged.
pub async fn rotate_credentials(
    conn: &DatabaseConnection,
    key_ring: &KeyRing,
) -> Result<RotationReport, RotateCredentialsError> {
    let tx = conn
        .begin()
        .await
        .map_err(|_| RotateCredentialsError::DatabaseUnavailable)?;
    let rows = Entity::find()
        .all(&tx)
        .await
        .map_err(|_| RotateCredentialsError::DatabaseUnavailable)?;
    let mut report = RotationReport::default();

    for row in rows {
        let sealed = match (
            row.api_key_ciphertext,
            row.api_key_key_id,
            row.api_key_alg_version,
        ) {
            (None, None, None) => continue,
            (Some(ciphertext_base64), Some(key_id), Some(alg_version)) => SealedSecret {
                ciphertext_base64,
                key_id,
                alg_version: u16::try_from(alg_version)
                    .map_err(|_| RotateCredentialsError::CredentialUnreadable)?,
            },
            _ => return Err(RotateCredentialsError::CredentialUnreadable),
        };

        let plaintext = key_ring
            .open(AI_PROVIDER_KEY_CONTEXT, &sealed)
            .map_err(|_| RotateCredentialsError::CredentialUnreadable)?;

        if sealed.key_id == key_ring.active_key_id()
            && sealed.alg_version == secret_crypto::ALG_VERSION
        {
            report.skipped += 1;
            continue;
        }

        let resealed = key_ring
            .seal(AI_PROVIDER_KEY_CONTEXT, &plaintext)
            .map_err(|_| RotateCredentialsError::CredentialUnreadable)?;
        let alg_version = i16::try_from(resealed.alg_version)
            .map_err(|_| RotateCredentialsError::CredentialUnreadable)?;
        let result = tx
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE ai_provider_settings
                 SET api_key_ciphertext = $1,
                     api_key_key_id = $2,
                     api_key_alg_version = $3,
                     api_key_updated_at = now(),
                     updated_at = now(),
                     updated_by = 'rotate-credentials'
                 WHERE id = $4",
                [
                    resealed.ciphertext_base64.into(),
                    resealed.key_id.into(),
                    alg_version.into(),
                    row.id.into(),
                ],
            ))
            .await
            .map_err(|_| RotateCredentialsError::DatabaseUnavailable)?;
        if result.rows_affected() != 1 {
            return Err(RotateCredentialsError::DatabaseUnavailable);
        }
        report.rotated += 1;
    }

    tx.commit()
        .await
        .map_err(|_| RotateCredentialsError::DatabaseUnavailable)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_A: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    #[test]
    fn report_summary_contains_counts_only() {
        let report = RotationReport {
            rotated: 1,
            skipped: 2,
            failed: 0,
        };
        assert_eq!(report.summary(), "rotated=1 skipped=2 failed=0");
    }

    #[test]
    fn errors_display_without_secrets() {
        assert_eq!(
            RotateCredentialsError::DatabaseUnavailable.to_string(),
            "database unavailable"
        );
        assert_eq!(
            RotateCredentialsError::CredentialUnreadable.to_string(),
            "stored credential unreadable"
        );
    }

    #[tokio::test]
    async fn disconnected_database_fails_closed_without_panic() {
        let key = secret_crypto::MasterKey::from_base64("key", KEY_A).expect("key");
        let ring = KeyRing::new(key, None).expect("ring");
        let conn = DatabaseConnection::Disconnected;
        assert_eq!(
            rotate_credentials(&conn, &ring).await,
            Err(RotateCredentialsError::DatabaseUnavailable)
        );
    }
}
