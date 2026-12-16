//! `CmsTokenLayer` (R22): authenticates the gateway's protected, administrator and backup
//! mounts with a CMS access token for the API audience and a live, briefly cached role
//! lookup. Only the `Authorization: Bearer` header is read; GoTrue JWTs get 401.

use std::sync::Arc;

use axum::{extract::Request, http::StatusCode, response::IntoResponse};
use domain_interface::AuthenticatedActor;
use sea_orm::DatabaseConnection;
use tower::{Layer, Service};

use crate::domain::config::{OAuthConfig, SCOPE_CMS_API};
use crate::domain::roles::RoleDenied;
use crate::infra::role_lookup::RoleCache;

const MISSING: &str = r#"{"error":"Missing Authorization header"}"#;
const INVALID: &str = r#"{"error":"invalid token"}"#;
const FORBIDDEN: &str = r#"{"error":"Insufficient permissions"}"#;
const UNAVAILABLE: &str = r#"{"error":"role lookup unavailable"}"#;

#[derive(Clone, Debug)]
pub struct CmsTokenLayer {
    conn: Arc<DatabaseConnection>,
    cfg: Arc<OAuthConfig>,
    cache: Arc<RoleCache>,
    required_roles: Arc<Vec<String>>,
}

impl CmsTokenLayer {
    pub fn new(
        conn: Arc<DatabaseConnection>,
        cfg: Arc<OAuthConfig>,
        cache: Arc<RoleCache>,
        required_roles: Vec<String>,
    ) -> Self {
        Self {
            conn,
            cfg,
            cache,
            required_roles: Arc::new(required_roles),
        }
    }
}

impl<S> Layer<S> for CmsTokenLayer {
    type Service = CmsTokenMiddleware<S>;

    fn layer(&self, inner: S) -> Self::Service {
        CmsTokenMiddleware {
            inner,
            layer: self.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CmsTokenMiddleware<S> {
    inner: S,
    layer: CmsTokenLayer,
}

fn reply(status: StatusCode, body: &'static str) -> axum::response::Response {
    (status, body).into_response()
}

impl<S> Service<Request> for CmsTokenMiddleware<S>
where
    S: Service<Request, Response = axum::response::Response> + Clone + Send + 'static,
    S::Future: Send,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Self::Response, Self::Error>> + Send>,
    >;

    fn poll_ready(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, mut req: Request) -> Self::Future {
        let layer = self.layer.clone();
        let mut inner = self.inner.clone();
        Box::pin(async move {
            let token = req
                .headers()
                .get("Authorization")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .map(str::to_owned);
            let Some(token) = token else {
                return Ok(reply(StatusCode::UNAUTHORIZED, MISSING));
            };
            if crate::looks_like_jwt(&token) {
                return Ok(reply(StatusCode::UNAUTHORIZED, INVALID));
            }
            let Some(subject) = crate::verify_access_token(
                layer.conn.as_ref(),
                &layer.cfg.key,
                &token,
                &layer.cfg.api_resource_url,
                SCOPE_CMS_API,
            )
            .await
            else {
                return Ok(reply(StatusCode::UNAUTHORIZED, INVALID));
            };
            let identity = match layer.cache.get_or_lookup(&subject.sub).await {
                Ok(identity) => identity,
                Err(RoleDenied::Unconfigured) => {
                    return Ok(reply(StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE))
                }
                Err(RoleDenied::Denied) => return Ok(reply(StatusCode::FORBIDDEN, FORBIDDEN)),
            };
            if !identity
                .roles
                .iter()
                .any(|r| layer.required_roles.contains(r))
            {
                return Ok(reply(StatusCode::FORBIDDEN, FORBIDDEN));
            }
            req.extensions_mut().insert(AuthenticatedActor {
                user_id: subject.sub,
                email: identity.email,
                primary_role: "authenticated".to_string(),
                app_roles: identity.roles,
            });
            inner.call(req).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::config::{test_config, SCOPE_MCP_READ};
    use crate::domain::roles::{ADMIN_ROLE, WRITER_ROLE};
    use crate::infra::oauth_store::{insert_access, TokenGrant};
    use crate::test_lock::ENV_LOCK;
    use axum::body::Body;
    use std::convert::Infallible;
    use std::time::Duration;
    use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const SUB: &str = "5c9c81c9-95d4-45de-8599-613230dc807f";
    const JWT_SECRET: &str = "layer-test-gotrue-secret-32-bytes!!";

    struct Fixture {
        conn: Arc<DatabaseConnection>,
        cfg: Arc<OAuthConfig>,
        _roles: Option<MockServer>,
    }

    async fn fixture(roles: Option<serde_json::Value>) -> Fixture {
        let space = setup_test_space().await;
        let conn = space.postgres.get_database_connection().await;
        crate::migrations::run(&conn).await.unwrap();
        space.keep_until_exit();
        for name in [
            "SUPABASE_INTERNAL_URL",
            "SUPABASE_URL",
            "SUPABASE_SERVICE_ROLE_KEY",
        ] {
            std::env::remove_var(name);
        }
        let server = match roles {
            Some(roles) => {
                let server = MockServer::start().await;
                Mock::given(method("GET"))
                    .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                        "id": SUB, "email": "a@example.com", "app_metadata": {"roles": roles}
                    })))
                    .mount(&server)
                    .await;
                std::env::set_var("SUPABASE_INTERNAL_URL", server.uri());
                std::env::set_var("SUPABASE_SERVICE_ROLE_KEY", "service");
                Some(server)
            }
            None => None,
        };
        Fixture {
            conn: Arc::new(conn),
            cfg: Arc::new(test_config(false)),
            _roles: server,
        }
    }

    async fn token(f: &Fixture, resource: &str, scope: &str) -> String {
        let token = crate::domain::secrets::generate_secret().unwrap();
        let grant = TokenGrant {
            client_id: "cms-admin",
            sub: SUB,
            resource,
            scope,
        };
        insert_access(f.conn.as_ref(), &f.cfg.key, &token, &grant)
            .await
            .unwrap();
        token
    }

    fn layer(f: &Fixture, roles: &[&str]) -> CmsTokenLayer {
        CmsTokenLayer::new(
            f.conn.clone(),
            f.cfg.clone(),
            Arc::new(RoleCache::new(Duration::from_secs(30))),
            roles.iter().map(|r| r.to_string()).collect(),
        )
    }

    /// Run one request; returns the status and the body (the inner service echoes the actor).
    async fn run(layer: &CmsTokenLayer, bearer: Option<&str>) -> (StatusCode, String) {
        let inner = tower::service_fn(|req: Request| async move {
            let actor = req.extensions().get::<AuthenticatedActor>().cloned();
            Ok::<_, Infallible>(format!("{actor:?}").into_response())
        });
        let mut builder = axum::http::Request::builder().uri("/protected");
        if let Some(bearer) = bearer {
            builder = builder.header("Authorization", format!("Bearer {bearer}"));
        }
        let res = layer
            .layer(inner)
            .call(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn gotrue_jwt(roles: &[&str]) -> String {
        let claims = serde_json::json!({
            "sub": SUB, "email": "j@example.com", "aud": "authenticated", "role": "authenticated",
            "exp": 4102444800i64, "iat": 1700000000i64, "app_metadata": {"roles": roles}
        });
        jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(JWT_SECRET.as_bytes()).unwrap(),
        )
        .unwrap()
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the role lookup reads env per call
    async fn header_jwt_and_token_checks() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture(Some(serde_json::json!([ADMIN_ROLE]))).await;
        let both = [WRITER_ROLE, ADMIN_ROLE];
        assert_eq!(
            run(&layer(&f, &both), None).await,
            (StatusCode::UNAUTHORIZED, MISSING.to_string())
        );
        let jwt = gotrue_jwt(&[ADMIN_ROLE]);
        assert_eq!(
            run(&layer(&f, &both), Some(&jwt)).await.0,
            StatusCode::UNAUTHORIZED,
            "a GoTrue JWT"
        );
        assert_eq!(
            run(&layer(&f, &both), Some("unknown-opaque-token")).await,
            (StatusCode::UNAUTHORIZED, INVALID.to_string())
        );
        let mcp = token(&f, &f.cfg.resource_url, SCOPE_MCP_READ).await;
        assert_eq!(
            run(&layer(&f, &both), Some(&mcp)).await,
            (StatusCode::UNAUTHORIZED, INVALID.to_string()),
            "an MCP-audience token"
        );
        let api = token(&f, &f.cfg.api_resource_url, SCOPE_CMS_API).await;
        let (status, body) = run(&layer(&f, &[ADMIN_ROLE]), Some(&api)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains(SUB) && body.contains("a@example.com"),
            "{body}"
        );
        assert!(
            body.contains(ADMIN_ROLE) && body.contains("\"authenticated\""),
            "{body}"
        );
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the role lookup reads env per call
    async fn role_lookup_outcomes() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fixture(None).await;
        let api = token(&f, &f.cfg.api_resource_url, SCOPE_CMS_API).await;
        assert_eq!(
            run(&layer(&f, &[ADMIN_ROLE]), Some(&api)).await,
            (StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE.to_string())
        );
        let f = fixture(Some(serde_json::json!([]))).await;
        let api = token(&f, &f.cfg.api_resource_url, SCOPE_CMS_API).await;
        assert_eq!(
            run(&layer(&f, &[WRITER_ROLE, ADMIN_ROLE]), Some(&api)).await,
            (StatusCode::FORBIDDEN, FORBIDDEN.to_string()),
            "no CMS role"
        );
        let f = fixture(Some(serde_json::json!([WRITER_ROLE]))).await;
        let api = token(&f, &f.cfg.api_resource_url, SCOPE_CMS_API).await;
        assert_eq!(
            run(&layer(&f, &[ADMIN_ROLE]), Some(&api)).await,
            (StatusCode::FORBIDDEN, FORBIDDEN.to_string()),
            "writer on an administrator-only layer"
        );
        assert_eq!(
            run(&layer(&f, &[WRITER_ROLE, ADMIN_ROLE]), Some(&api))
                .await
                .0,
            StatusCode::OK
        );
        for name in ["SUPABASE_INTERNAL_URL", "SUPABASE_SERVICE_ROLE_KEY"] {
            std::env::remove_var(name);
        }
    }
}
