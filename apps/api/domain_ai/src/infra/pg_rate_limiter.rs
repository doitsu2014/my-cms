use std::sync::Arc;

use async_trait::async_trait;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement, TransactionTrait};
use sha2::{Digest, Sha256};

use crate::{
    domain::error::AiError,
    ports::rate_limiter::{RateLimitDecision, RateLimiter},
};

pub const RATE_LIMIT_WINDOW_SECONDS: i64 = 60;
pub const RATE_LIMIT_MAX_REQUESTS: i64 = 10;
pub const CLEANUP_SQL: &str =
    "DELETE FROM ai_rate_limit_events WHERE requested_at < now() - interval '1 hour'";

/// PostgreSQL-backed atomic per-user sliding-window limiter.
#[derive(Debug, Clone)]
pub struct PgRateLimiter {
    db: Arc<DatabaseConnection>,
}

impl PgRateLimiter {
    pub fn new(db: Arc<DatabaseConnection>) -> Self {
        Self { db }
    }

    /// Deletes rate-limit events older than one hour (called periodically by the service).
    pub async fn cleanup_expired(&self) -> Result<u64, AiError> {
        let result = self
            .db
            .execute_unprepared(CLEANUP_SQL)
            .await
            .map_err(|_| AiError::Internal)?;
        Ok(result.rows_affected())
    }
}

pub(crate) fn advisory_lock_key(user_id: &str) -> i64 {
    let digest = Sha256::digest(format!("ai-rate-limit:{user_id}").as_bytes());
    let bytes: [u8; 8] = digest[..8].try_into().expect("sha256 is at least 8 bytes");
    i64::from_be_bytes(bytes)
}

#[async_trait]
impl RateLimiter for PgRateLimiter {
    async fn try_acquire(&self, user_id: &str) -> Result<RateLimitDecision, AiError> {
        let tx = self
            .db
            .as_ref()
            .begin()
            .await
            .map_err(|_| AiError::Internal)?;

        let lock_key = advisory_lock_key(user_id);
        tx.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT pg_advisory_xact_lock($1)",
            [lock_key.into()],
        ))
        .await
        .map_err(|_| AiError::Internal)?;

        // Drop events that have left the window for this user.
        tx.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "DELETE FROM ai_rate_limit_events
             WHERE user_id = $1 AND requested_at < now() - interval '60 seconds'",
            [user_id.into()],
        ))
        .await
        .map_err(|_| AiError::Internal)?;

        let row = tx
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT COUNT(*)::bigint AS event_count,
                        COALESCE(
                          GREATEST(1, LEAST(60, CEIL(EXTRACT(EPOCH FROM (MIN(requested_at) + interval '60 seconds' - now()))))),
                          1
                        )::bigint AS retry_after
                 FROM ai_rate_limit_events
                 WHERE user_id = $1",
                [user_id.into()],
            ))
            .await
            .map_err(|_| AiError::Internal)?
            .ok_or(AiError::Internal)?;

        let count: i64 = row
            .try_get("", "event_count")
            .map_err(|_| AiError::Internal)?;
        let retry_after: i64 = row
            .try_get("", "retry_after")
            .map_err(|_| AiError::Internal)?;

        if count >= RATE_LIMIT_MAX_REQUESTS {
            tx.rollback().await.map_err(|_| AiError::Internal)?;
            let retry_after_seconds = u64::try_from(retry_after).unwrap_or(1).clamp(1, 60);
            return Ok(RateLimitDecision::Rejected {
                retry_after_seconds,
            });
        }

        tx.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO ai_rate_limit_events (user_id, requested_at) VALUES ($1, now())",
            [user_id.into()],
        ))
        .await
        .map_err(|_| AiError::Internal)?;

        tx.commit().await.map_err(|_| AiError::Internal)?;
        Ok(RateLimitDecision::Allowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advisory_lock_key_is_deterministic_and_user_specific() {
        assert_eq!(advisory_lock_key("user-a"), advisory_lock_key("user-a"));
        assert_ne!(advisory_lock_key("user-a"), advisory_lock_key("user-b"));
    }

    #[test]
    fn cleanup_sql_targets_rows_older_than_one_hour() {
        assert!(CLEANUP_SQL.contains("interval '1 hour'"));
        assert!(CLEANUP_SQL.contains("ai_rate_limit_events"));
    }
}
