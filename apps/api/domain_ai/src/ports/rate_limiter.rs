use async_trait::async_trait;

use crate::domain::error::AiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateLimitDecision {
    Allowed,
    Rejected { retry_after_seconds: u64 },
}

/// Shared atomic per-user sliding-window limiter.
#[async_trait]
pub trait RateLimiter: Send + Sync {
    async fn try_acquire(&self, user_id: &str) -> Result<RateLimitDecision, AiError>;
}
