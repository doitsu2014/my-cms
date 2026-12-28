use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use domain_interface::{
    DomainConfigError, DomainContext, DomainService, HealthDescriptor, MigrationDescriptor,
    RouteRegistration,
};
use sea_orm::ConnectionTrait;

use crate::domain::config::AiConfigState;

#[derive(Debug, Clone)]
pub struct DomainAiService {
    config: Arc<AiConfigState>,
}

impl DomainAiService {
    /// Loads AI configuration from the process environment. A missing key never crashes startup.
    pub fn new() -> Self {
        Self {
            config: Arc::new(AiConfigState::from_env()),
        }
    }

    /// Test constructor with injected configuration.
    pub fn with_config(config: AiConfigState) -> Self {
        Self {
            config: Arc::new(config),
        }
    }

    pub fn config(&self) -> &Arc<AiConfigState> {
        &self.config
    }
}

impl Default for DomainAiService {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl DomainService for DomainAiService {
    fn health(&self) -> HealthDescriptor {
        HealthDescriptor {
            name: "domain-ai",
            version: env!("CARGO_PKG_VERSION"),
        }
    }

    /// Missing AI key storage is non-fatal and reported through `keyStorageAvailable`, so the
    /// domain declares no required environment variables.
    fn required_env(&self) -> &'static [&'static str] {
        &[]
    }

    fn validate_config(&self) -> Result<(), DomainConfigError> {
        Ok(())
    }

    fn migrations(&self) -> Vec<MigrationDescriptor> {
        crate::migrations::migration_descriptors()
    }

    fn register_routes(&self, ctx: &DomainContext) -> Vec<RouteRegistration> {
        crate::api::routes(ctx, self.config.clone())
    }

    async fn startup_health(&self, ctx: &DomainContext) -> Result<(), DomainConfigError> {
        ctx.conn
            .execute_unprepared("SELECT 1")
            .await
            .map_err(|_| DomainConfigError::StartupHealth("ai database probe failed".to_owned()))?;
        // Periodic cleanup bounds dormant rate-limit rows; errors log a stable code only.
        let limiter = crate::infra::pg_rate_limiter::PgRateLimiter::new(ctx.conn.clone());
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(600));
            loop {
                interval.tick().await;
                if limiter.cleanup_expired().await.is_err() {
                    tracing::warn!(
                        outcome = "error",
                        error_code = "AI_CLEANUP_FAILED",
                        "ai rate-limit cleanup failed"
                    );
                }
            }
        });
        Ok(())
    }

    async fn run_migrations(
        &self,
        conn: &sea_orm::DatabaseConnection,
        _descriptors: &[MigrationDescriptor],
    ) -> Result<(), DomainConfigError> {
        crate::migrations_cli::run(conn).await.map_err(|_| {
            DomainConfigError::MigrationExecution("domain_ai migration failed".to_owned())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_context() -> DomainContext {
        use async_graphql::dynamic::{Field, FieldFuture, Object, Schema, TypeRef};
        use async_graphql::Value;

        let schema = || {
            Arc::new(
                Schema::build("Query", None, None)
                    .register(Object::new("Query").field(Field::new(
                        "placeholder",
                        TypeRef::named_nn("Boolean"),
                        |_| FieldFuture::new(async { Ok(Some(Value::from(true))) }),
                    )))
                    .finish()
                    .expect("schema"),
            )
        };
        DomainContext {
            conn: Arc::new(sea_orm::DatabaseConnection::Disconnected),
            graphql_immutable: schema(),
            graphql_mutable: schema(),
        }
    }

    #[test]
    fn service_exposes_stable_health_and_empty_config_contract() {
        let service = DomainAiService::new();
        assert_eq!(service.health().name, "domain-ai");
        assert!(service.required_env().is_empty());
        assert!(service.validate_config().is_ok());
    }

    #[test]
    fn service_owns_two_migrations_in_order() {
        let service = DomainAiService::new();
        let ids: Vec<&str> = service.migrations().into_iter().map(|d| d.id).collect();
        assert_eq!(
            ids,
            vec![
                "m20261228_000001_ai_provider_settings",
                "m20261228_000002_ai_rate_limit_events"
            ]
        );
    }

    #[test]
    fn service_registers_administrator_and_protected_routes() {
        let service = DomainAiService::new();
        let routes = service.register_routes(&stub_context());
        assert_eq!(routes.len(), 2);
        assert!(routes.iter().any(|route| {
            route.mount == domain_interface::Mount::Administrator && route.prefix == "/ai"
        }));
        assert!(routes.iter().any(|route| {
            route.mount == domain_interface::Mount::Protected && route.prefix == "/ai/suggestions"
        }));
    }
}
