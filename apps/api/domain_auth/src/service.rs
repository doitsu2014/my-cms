//! `DomainAuthService` — `domain_interface::DomainService` implementation for
//! the auth domain.
//!
//! The gateway composition root constructs this service once and queries it
//! through the `DomainService` trait for routing, migrations, and health.
//! The crate ships no binary of its own.

use async_trait::async_trait;
use domain_interface::{
    DomainConfigError, DomainContext, DomainService, HealthDescriptor, MigrationDescriptor,
    RouteRegistration,
};

use crate::oauth::OAuthConfig;

/// `DomainAuthService` — the auth-domain service registered into the gateway.
#[derive(Debug, Clone, Default)]
pub struct DomainAuthService;

impl DomainAuthService {
    /// Build a `DomainAuthService`.
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl DomainService for DomainAuthService {
    fn health(&self) -> HealthDescriptor {
        HealthDescriptor {
            name: "domain-auth",
            version: env!("CARGO_PKG_VERSION"),
        }
    }

    fn required_env(&self) -> &'static [&'static str] {
        &[
            "SUPABASE_URL",
            "SUPABASE_JWT_SECRET",
            "AUTHORIZATION_AUDIENCE",
            "OAUTH_ISSUER",
            "OAUTH_SECRET_KEY",
            "MCP_RESOURCE_URL",
        ]
    }

    fn validate_config(&self) -> Result<(), DomainConfigError> {
        crate::domain::config::check_required_env(self.required_env())
            .map_err(DomainConfigError::MissingEnv)?;
        OAuthConfig::from_env()
            .map(|_| ())
            .map_err(|e| DomainConfigError::InvalidConfig(e.to_string()))
    }

    fn migrations(&self) -> Vec<MigrationDescriptor> {
        crate::oauth::migrations::migration_descriptors()
    }

    fn register_routes(&self, ctx: &DomainContext) -> Vec<RouteRegistration> {
        crate::api::oauth::registrations(ctx)
    }

    /// Starts the hourly purge of expired OAuth codes and tokens (R10a) and upserts the
    /// first-party `cms-admin` client (R20). Never fails startup: errors are logged.
    async fn startup_health(&self, ctx: &DomainContext) -> Result<(), DomainConfigError> {
        spawn_purge(ctx.conn.clone());
        match OAuthConfig::from_env() {
            Ok(cfg) => {
                if let Err(e) =
                    crate::infra::oauth_store::ensure_first_party_client(ctx.conn.as_ref(), &cfg)
                        .await
                {
                    tracing::error!(error = %e, "cms-admin client upsert failed");
                }
            }
            Err(e) => tracing::error!(error = %e, "cms-admin client not upserted: invalid config"),
        }
        Ok(())
    }

    async fn run_migrations(
        &self,
        conn: &sea_orm::DatabaseConnection,
        _descriptors: &[MigrationDescriptor],
    ) -> Result<(), DomainConfigError> {
        crate::oauth::migrations::run(conn)
            .await
            .map_err(|e| DomainConfigError::MigrationExecution(format!("domain_auth: {e}")))
    }
}

const PURGE_EVERY: std::time::Duration = std::time::Duration::from_secs(3600);
const PURGE_GRACE_HOURS: i64 = 24;

fn spawn_purge(conn: std::sync::Arc<sea_orm::DatabaseConnection>) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(PURGE_EVERY);
        loop {
            tick.tick().await;
            let grace = chrono::Duration::hours(PURGE_GRACE_HOURS);
            match crate::infra::oauth_store::purge_expired(conn.as_ref(), grace).await {
                Ok(removed) => tracing::info!(removed, "oauth purge of expired rows"),
                Err(e) => tracing::warn!(error = %e, "oauth purge failed"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_lock::{with_env_var, ENV_LOCK};

    const OAUTH_KEY: &str = "oauth-secret-key-32-bytes-minimum!";
    const LEGACY: &str = "mcp-credential-hmac-key-32b-min!!";
    const JWT: &str = "gotrue-jwt-secret-not-oauth-key!!";
    const ISSUER: &str = "http://127.0.0.1:8989";
    const SUPA: &str = "http://127.0.0.1:54321";
    const RESOURCE: &str = "http://127.0.0.1:8989/mcp";

    fn with_base_env<F: FnOnce() -> R, R>(f: F) -> R {
        with_env_var("SUPABASE_URL", Some(SUPA), || {
            with_env_var("SUPABASE_JWT_SECRET", Some(JWT), || {
                with_env_var("AUTHORIZATION_AUDIENCE", Some("authenticated"), || {
                    with_env_var("OAUTH_ISSUER", Some(ISSUER), || {
                        with_env_var("OAUTH_SECRET_KEY", Some(OAUTH_KEY), || {
                            with_env_var("MCP_CREDENTIAL_HMAC_KEY", Some(LEGACY), || {
                                with_env_var("MCP_RESOURCE_URL", Some(RESOURCE), || {
                                    with_env_var("HOST", None, f)
                                })
                            })
                        })
                    })
                })
            })
        })
    }

    #[test]
    fn domain_auth_service_is_object_safe() {
        let _: Box<dyn DomainService> = Box::new(DomainAuthService::new());
    }

    #[test]
    fn domain_auth_service_health_descriptor() {
        let service = DomainAuthService::new();
        let health = service.health();
        assert_eq!(health.name, "domain-auth");
        assert!(!health.version.is_empty());
    }

    #[test]
    fn domain_auth_service_required_env_lists_auth_vars_only() {
        let service = DomainAuthService::new();
        let env = service.required_env();
        assert_eq!(env.len(), 6);
        assert!(env.contains(&"SUPABASE_URL"));
        assert!(env.contains(&"SUPABASE_JWT_SECRET"));
        assert!(env.contains(&"AUTHORIZATION_AUDIENCE"));
        assert!(env.contains(&"OAUTH_ISSUER"));
        assert!(env.contains(&"OAUTH_SECRET_KEY"));
        assert!(env.contains(&"MCP_RESOURCE_URL"));
    }

    #[test]
    fn domain_auth_service_migrations_lists_oauth() {
        let service = DomainAuthService::new();
        assert_eq!(service.migrations().len(), 1);
    }

    #[test]
    fn validate_config_returns_missing_env_for_supabase_url_when_unset() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let service = DomainAuthService::new();
        let result = with_env_var("SUPABASE_URL", None, || {
            with_env_var("SUPABASE_JWT_SECRET", Some(JWT), || {
                with_env_var("AUTHORIZATION_AUDIENCE", Some("authenticated"), || {
                    with_env_var("OAUTH_ISSUER", Some(ISSUER), || {
                        with_env_var("OAUTH_SECRET_KEY", Some(OAUTH_KEY), || {
                            service.validate_config()
                        })
                    })
                })
            })
        });
        match result {
            Err(DomainConfigError::MissingEnv(v)) => assert_eq!(v, "SUPABASE_URL"),
            other => panic!("expected MissingEnv(SUPABASE_URL), got {:?}", other),
        }
    }

    #[test]
    fn validate_config_returns_missing_env_for_supabase_jwt_secret_when_unset() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let service = DomainAuthService::new();
        let result = with_env_var("SUPABASE_JWT_SECRET", None, || {
            with_env_var("SUPABASE_URL", Some(SUPA), || {
                with_env_var("AUTHORIZATION_AUDIENCE", Some("authenticated"), || {
                    with_env_var("OAUTH_ISSUER", Some(ISSUER), || {
                        with_env_var("OAUTH_SECRET_KEY", Some(OAUTH_KEY), || {
                            service.validate_config()
                        })
                    })
                })
            })
        });
        match result {
            Err(DomainConfigError::MissingEnv(v)) => assert_eq!(v, "SUPABASE_JWT_SECRET"),
            other => panic!("expected MissingEnv(SUPABASE_JWT_SECRET), got {:?}", other),
        }
    }

    #[test]
    fn validate_config_returns_missing_env_for_authorization_audience_when_unset() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let service = DomainAuthService::new();
        let result = with_env_var("AUTHORIZATION_AUDIENCE", None, || {
            with_env_var("SUPABASE_URL", Some(SUPA), || {
                with_env_var("SUPABASE_JWT_SECRET", Some(JWT), || {
                    with_env_var("OAUTH_ISSUER", Some(ISSUER), || {
                        with_env_var("OAUTH_SECRET_KEY", Some(OAUTH_KEY), || {
                            service.validate_config()
                        })
                    })
                })
            })
        });
        match result {
            Err(DomainConfigError::MissingEnv(v)) => assert_eq!(v, "AUTHORIZATION_AUDIENCE"),
            other => panic!(
                "expected MissingEnv(AUTHORIZATION_AUDIENCE), got {:?}",
                other
            ),
        }
    }

    #[test]
    fn validate_config_fails_when_oauth_key_missing_or_short_or_reused() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let service = DomainAuthService::new();
        let missing = with_base_env(|| {
            with_env_var("OAUTH_SECRET_KEY", None, || service.validate_config())
        });
        match missing {
            Err(DomainConfigError::MissingEnv(v)) => assert_eq!(v, "OAUTH_SECRET_KEY"),
            other => panic!("expected missing OAUTH_SECRET_KEY, got {:?}", other),
        }
        let short = with_base_env(|| {
            with_env_var("OAUTH_SECRET_KEY", Some("short"), || service.validate_config())
        });
        assert!(matches!(short, Err(DomainConfigError::InvalidConfig(_))));
        let reused_legacy = with_base_env(|| {
            with_env_var("OAUTH_SECRET_KEY", Some(LEGACY), || service.validate_config())
        });
        assert!(matches!(
            reused_legacy,
            Err(DomainConfigError::InvalidConfig(_))
        ));
        let reused_jwt = with_base_env(|| {
            with_env_var("OAUTH_SECRET_KEY", Some(JWT), || service.validate_config())
        });
        assert!(matches!(reused_jwt, Err(DomainConfigError::InvalidConfig(_))));
    }

    #[test]
    fn validate_config_fails_when_issuer_equals_gotrue_url() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let service = DomainAuthService::new();
        let result = with_base_env(|| {
            with_env_var("OAUTH_ISSUER", Some(SUPA), || service.validate_config())
        });
        assert!(matches!(result, Err(DomainConfigError::InvalidConfig(_))));
    }

    #[test]
    fn validate_config_requires_resource_url_and_https_when_proxied() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let service = DomainAuthService::new();
        let missing = with_base_env(|| {
            with_env_var("MCP_RESOURCE_URL", None, || service.validate_config())
        });
        match missing {
            Err(DomainConfigError::MissingEnv(v)) => assert_eq!(v, "MCP_RESOURCE_URL"),
            other => panic!("expected missing MCP_RESOURCE_URL, got {:?}", other),
        }
        let http_issuer = with_base_env(|| {
            with_env_var("HOST", Some("0.0.0.0"), || {
                with_env_var("OAUTH_ISSUER", Some("http://cms.example"), || {
                    with_env_var("MCP_RESOURCE_URL", Some("https://cms.example/mcp"), || {
                        service.validate_config()
                    })
                })
            })
        });
        match http_issuer {
            Err(DomainConfigError::InvalidConfig(m)) => assert!(m.contains("OAUTH_ISSUER"), "{m}"),
            other => panic!("expected InvalidConfig(OAUTH_ISSUER), got {:?}", other),
        }
        let http_resource = with_base_env(|| {
            with_env_var("HOST", Some("0.0.0.0"), || {
                with_env_var("OAUTH_ISSUER", Some("https://cms.example"), || {
                    with_env_var("MCP_RESOURCE_URL", Some("http://cms.example/mcp"), || {
                        service.validate_config()
                    })
                })
            })
        });
        match http_resource {
            Err(DomainConfigError::InvalidConfig(m)) => {
                assert!(m.contains("MCP_RESOURCE_URL"), "{m}")
            }
            other => panic!("expected InvalidConfig(MCP_RESOURCE_URL), got {:?}", other),
        }
        let proxied_https = with_base_env(|| {
            with_env_var("HOST", Some("0.0.0.0"), || {
                with_env_var("OAUTH_ISSUER", Some("https://cms.example"), || {
                    with_env_var("MCP_RESOURCE_URL", Some("https://cms.example/mcp"), || {
                        service.validate_config()
                    })
                })
            })
        });
        assert!(proxied_https.is_ok(), "{:?}", proxied_https);
    }

    #[test]
    fn validate_config_succeeds_when_all_required_env_vars_are_set() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let service = DomainAuthService::new();
        let result = with_base_env(|| service.validate_config());
        assert!(result.is_ok(), "expected Ok(()), got {:?}", result);
    }
}
