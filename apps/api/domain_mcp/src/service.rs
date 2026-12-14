use async_trait::async_trait;
use domain_interface::{
    DomainConfigError, DomainContext, DomainService, HealthDescriptor, MigrationDescriptor,
    RouteRegistration,
};
use sea_orm::ConnectionTrait;

#[derive(Debug, Clone, Default)]
pub struct DomainMcpService;

impl DomainMcpService {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl DomainService for DomainMcpService {
    fn health(&self) -> HealthDescriptor {
        HealthDescriptor {
            name: "domain-mcp",
            version: env!("CARGO_PKG_VERSION"),
        }
    }

    fn required_env(&self) -> &'static [&'static str] {
        &[
            "DATABASE_URL",
            "SUPABASE_URL",
            "SUPABASE_SERVICE_ROLE_KEY",
            "MCP_CREDENTIAL_HMAC_KEY",
            "OAUTH_SECRET_KEY",
            "OAUTH_ISSUER",
        ]
    }

    fn validate_config(&self) -> Result<(), DomainConfigError> {
        for var in self.required_env() {
            if std::env::var(var).is_err() {
                return Err(DomainConfigError::MissingEnv(var));
            }
        }
        let flag = std::env::var("MCP_MUTATIONS_ENABLED");
        let flag = match &flag {
            Ok(value) => Some(value.as_str()),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => return Err(DomainConfigError::InvalidConfig("invalid MCP_MUTATIONS_ENABLED".into())),
        };
        crate::auth::mutation_policy(flag)
            .map_err(|e| DomainConfigError::InvalidConfig(e.into()))?;
        crate::credentials::hmac_key_from_env()
            .map_err(DomainConfigError::InvalidConfig)?;
        domain_auth::oauth_key_from_env()
            .map_err(|e| DomainConfigError::InvalidConfig(e.into()))?;
        Ok(())
    }

    fn migrations(&self) -> Vec<MigrationDescriptor> {
        crate::migrations::migration_descriptors()
    }

    fn register_routes(&self, ctx: &DomainContext) -> Vec<RouteRegistration> {
        crate::routes::registrations(ctx)
    }

    async fn startup_health(&self, ctx: &DomainContext) -> Result<(), DomainConfigError> {
        ctx.conn
            .execute_unprepared("SELECT 1")
            .await
            .map_err(|e| DomainConfigError::StartupHealth(format!("mcp probe failed: {e}")))?;
        Ok(())
    }

    async fn run_migrations(
        &self,
        conn: &sea_orm::DatabaseConnection,
        _descriptors: &[MigrationDescriptor],
    ) -> Result<(), DomainConfigError> {
        crate::migrations::run(conn)
            .await
            .map_err(|e| DomainConfigError::MigrationExecution(format!("domain_mcp: {e}")))
    }
}
