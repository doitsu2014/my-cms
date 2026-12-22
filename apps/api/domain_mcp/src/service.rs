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
            "MCP_RESOURCE_URL",
        ]
    }

    fn validate_config(&self) -> Result<(), DomainConfigError> {
        crate::domain::config::check_required_env(self.required_env())
            .map_err(DomainConfigError::MissingEnv)?;
        crate::domain::config::McpConfig::from_env()
            .map(drop)
            .map_err(DomainConfigError::InvalidConfig)
    }

    fn migrations(&self) -> Vec<MigrationDescriptor> {
        crate::migrations::migration_descriptors()
    }

    fn register_routes(&self, ctx: &DomainContext) -> Vec<RouteRegistration> {
        crate::api::credentials::registrations(ctx)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    const BASE: [(&str, &str); 9] = [
        (
            "DATABASE_URL",
            "postgres://postgres:postgres@127.0.0.1:1/postgres",
        ),
        ("SUPABASE_URL", "http://127.0.0.1:54321"),
        ("SUPABASE_SERVICE_ROLE_KEY", "service"),
        ("SUPABASE_JWT_SECRET", "gotrue-jwt-secret-not-oauth-key!!"),
        (
            "MCP_CREDENTIAL_HMAC_KEY",
            "mcp-credential-hmac-key-32b-min!!",
        ),
        ("OAUTH_SECRET_KEY", "oauth-secret-key-32-bytes-minimum!"),
        ("OAUTH_ISSUER", "http://127.0.0.1:8989"),
        ("MCP_RESOURCE_URL", "http://127.0.0.1:8989/mcp"),
        ("HOST", "127.0.0.1"),
    ];

    /// Run `f` with the base env plus `overrides` (`None` removes a variable), then
    /// restore every touched variable.
    fn with_env<R>(overrides: &[(&str, Option<&str>)], f: impl FnOnce() -> R) -> R {
        let names: Vec<&str> = BASE
            .iter()
            .map(|(k, _)| *k)
            .chain(overrides.iter().map(|(k, _)| *k))
            .chain(["MCP_MUTATIONS_ENABLED"])
            .collect();
        let saved: Vec<(&str, Option<String>)> =
            names.iter().map(|k| (*k, std::env::var(k).ok())).collect();
        std::env::remove_var("MCP_MUTATIONS_ENABLED");
        for (k, v) in BASE {
            std::env::set_var(k, v);
        }
        for (k, v) in overrides {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        let result = f();
        for (k, v) in saved {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        result
    }

    #[test]
    fn validate_config_requires_resource_url() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let service = DomainMcpService::new();
        assert!(service.required_env().contains(&"MCP_RESOURCE_URL"));
        assert!(with_env(&[], || service.validate_config()).is_ok());
        match with_env(&[("MCP_RESOURCE_URL", None)], || service.validate_config()) {
            Err(DomainConfigError::MissingEnv(v)) => assert_eq!(v, "MCP_RESOURCE_URL"),
            other => panic!("expected MissingEnv(MCP_RESOURCE_URL), got {other:?}"),
        }
        let proxied_http = with_env(
            &[
                ("HOST", Some("0.0.0.0")),
                ("OAUTH_ISSUER", Some("https://cms.example")),
                ("MCP_RESOURCE_URL", Some("http://cms.example/mcp")),
            ],
            || service.validate_config(),
        );
        match proxied_http {
            Err(DomainConfigError::InvalidConfig(m)) => {
                assert!(m.contains("MCP_RESOURCE_URL"), "{m}")
            }
            other => panic!("expected InvalidConfig(MCP_RESOURCE_URL), got {other:?}"),
        }
    }

    #[test]
    fn validate_config_rejects_bad_max_result_bytes() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let service = DomainMcpService::new();
        for bad in ["0", "-1", "abc"] {
            match with_env(&[("MCP_MAX_RESULT_BYTES", Some(bad))], || {
                service.validate_config()
            }) {
                Err(DomainConfigError::InvalidConfig(m)) => {
                    assert!(m.contains("MCP_MAX_RESULT_BYTES"), "{bad}: {m}")
                }
                other => panic!("expected InvalidConfig for {bad}, got {other:?}"),
            }
        }
        assert!(
            with_env(&[("MCP_MAX_RESULT_BYTES", Some("1024"))], || service
                .validate_config())
            .is_ok()
        );
    }
}
