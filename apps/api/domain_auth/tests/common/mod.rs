//! Shared helpers for the `oauth_http` integration tests.
#![allow(dead_code)]

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use domain_auth::oauth::migrations;
use domain_auth::DomainAuthService;
use domain_interface::{DomainContext, DomainService};
use http_body_util::BodyExt;
use jsonwebtoken::{encode, EncodingKey, Header};
use sea_orm::DatabaseConnection;
use serde_json::{json, Value};
use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};
use tower::ServiceExt;
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const OAUTH_KEY: &str = "oauth-secret-key-32-bytes-minimum!";
pub const LEGACY: &str = "mcp-credential-hmac-key-32b-min!!";
pub const JWT: &str = "gotrue-jwt-secret-not-oauth-key!!";
pub const ISSUER: &str = "http://127.0.0.1:8989";
pub const RESOURCE: &str = "http://127.0.0.1:8989/mcp";
pub const USER: &str = "11111111-1111-1111-1111-111111111111";

fn schema() -> Arc<async_graphql::dynamic::Schema> {
    use async_graphql::dynamic::{Field, FieldFuture, Object, Schema, TypeRef};
    Arc::new(
        Schema::build("Query", None, None)
            .register(Object::new("Query").field(Field::new(
                "placeholder",
                TypeRef::named_nn("Boolean"),
                |_| FieldFuture::new(async { Ok(Some(async_graphql::Value::from(true))) }),
            )))
            .finish()
            .unwrap(),
    )
}

pub fn ctx(conn: DatabaseConnection) -> DomainContext {
    DomainContext {
        conn: Arc::new(conn),
        graphql_immutable: schema(),
        graphql_mutable: schema(),
    }
}

pub fn set_env() {
    std::env::set_var("OAUTH_ISSUER", ISSUER);
    std::env::set_var("OAUTH_SECRET_KEY", OAUTH_KEY);
    std::env::set_var("MCP_CREDENTIAL_HMAC_KEY", LEGACY);
    std::env::set_var("SUPABASE_JWT_SECRET", JWT);
    std::env::set_var("AUTHORIZATION_AUDIENCE", "authenticated");
    std::env::set_var("MCP_RESOURCE_URL", RESOURCE);
    std::env::remove_var("OAUTH_RATE_LIMIT_PER_MINUTE");
}

pub async fn db() -> DatabaseConnection {
    let space = setup_test_space().await;
    let db = space.postgres.get_database_connection().await;
    migrations::run(&db).await.unwrap();
    space.keep_until_exit();
    db
}

/// Router built from the current env (the OAuth config is snapshotted here).
pub async fn router(conn: DatabaseConnection) -> axum::Router {
    let cfg = domain_auth::oauth::OAuthConfig::from_env().unwrap();
    domain_auth::testing::ensure_first_party_client(&conn, &cfg)
        .await
        .unwrap();
    let ctx = ctx(conn);
    let regs = DomainAuthService::new().register_routes(&ctx);
    let mut app = axum::Router::new();
    for r in regs {
        app = app.merge(r.router);
    }
    app.with_state(ctx)
}

pub async fn json_body(res: axum::response::Response) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(json!({}))
}

pub async fn text_body(res: axum::response::Response) -> String {
    String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
}

pub fn jwt_for(sub: &str) -> String {
    jwt_with_roles(sub, &["my-headless-cms-writer"])
}

pub fn jwt_with_roles(sub: &str, roles: &[&str]) -> String {
    let claims = json!({
        "sub": sub,
        "email": "w@example.com",
        "aud": "authenticated",
        "role": "authenticated",
        "exp": 4102444800i64,
        "iat": 1700000000i64,
        "app_metadata": { "roles": roles }
    });
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(JWT.as_bytes()).unwrap(),
    )
    .unwrap()
}

pub async fn mock_roles(writer: bool) -> MockServer {
    let server = MockServer::start().await;
    let roles = if writer {
        json!(["my-headless-cms-writer"])
    } else {
        json!([])
    };
    Mock::given(method("GET"))
        .and(path_regex(r"/auth/v1/admin/users/.*"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": USER,
            "deleted_at": null,
            "banned_until": null,
            "app_metadata": { "roles": roles }
        })))
        .mount(&server)
        .await;
    std::env::set_var("SUPABASE_URL", server.uri());
    std::env::set_var("SUPABASE_INTERNAL_URL", server.uri());
    std::env::set_var("SUPABASE_SERVICE_ROLE_KEY", "service");
    server
}

pub fn s256(verifier: &str) -> String {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

pub async fn register_client(app: &axum::Router, redirect: &str) -> String {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"redirect_uris":[redirect],"client_name":"demo"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    json_body(res).await["client_id"].as_str().unwrap().to_string()
}

/// In-memory log writer for `tracing_subscriber::fmt`.
#[derive(Clone)]
pub struct Capture(pub Arc<std::sync::Mutex<String>>);

impl std::io::Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().push_str(&String::from_utf8_lossy(buf));
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Capture {
    type Writer = Capture;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Capture INFO+ logs of the current thread until the guard drops.
pub fn capture_logs() -> (
    Arc<std::sync::Mutex<String>>,
    tracing::subscriber::DefaultGuard,
) {
    let log_buf = Arc::new(std::sync::Mutex::new(String::new()));
    let subscriber = tracing_subscriber::fmt()
        .with_writer(Capture(log_buf.clone()))
        .with_max_level(tracing::Level::INFO)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    (log_buf, guard)
}

/// `/oauth/authorize?...` for `client_id` with redirect `http://127.0.0.1/cb`.
pub fn authorize_uri(client_id: &str, challenge: &str) -> String {
    format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource={RESOURCE}&code_challenge={challenge}&code_challenge_method=S256"
    )
}

/// Consent form body for `authorize_uri` (without `csrf` / `decision`).
pub fn consent_fields(client_id: &str, challenge: &str) -> String {
    format!(
        "client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource={RESOURCE}&code_challenge={challenge}&code_challenge_method=S256"
    )
}

/// The `oauth_csrf` value from a consent page response.
pub fn csrf_cookie(res: &axum::response::Response) -> String {
    let set_cookie = res
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    set_cookie
        .split(';')
        .next()
        .unwrap()
        .strip_prefix("oauth_csrf=")
        .unwrap()
        .to_string()
}

/// GET the consent page with `token`, then POST allow; returns the authorization code.
pub async fn authorize_and_consent(
    app: &axum::Router,
    client_id: &str,
    challenge: &str,
    token: &str,
) -> String {
    let uri = authorize_uri(client_id, challenge);
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&uri)
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let csrf = csrf_cookie(&res);
    let html = text_body(res).await;
    assert!(html.contains("Allow"));

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/authorize")
                .header("content-type", "application/x-www-form-urlencoded")
                .header("authorization", format!("Bearer {token}"))
                .header("cookie", format!("oauth_csrf={csrf}"))
                .body(Body::from(format!(
                    "{}&csrf={csrf}&decision=allow",
                    consent_fields(client_id, challenge)
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let loc = forward_url_from_granted(&text_body(res).await);
    let code = loc
        .split("code=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string();
    assert!(!code.contains('.'));
    code
}

/// The forward URL of the S4 "Access granted" page (its meta refresh target).
pub fn forward_url_from_granted(body: &str) -> String {
    let start = body.find("content=\"1;url=").expect("meta refresh") + "content=\"1;url=".len();
    let end = start + body[start..].find('"').expect("end of meta refresh");
    body[start..end]
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// POST a form body to `uri`.
pub async fn post_form(app: &axum::Router, uri: &str, body: String) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap()
}

/// Authorization-code grant with a prepared form body.
pub async fn exchange_code(app: &axum::Router, token_body: &str) -> axum::response::Response {
    post_form(app, "/oauth/token", token_body.to_string()).await
}

/// Token form body for the code grant of `authorize_uri`.
pub fn code_grant_body(code: &str, client_id: &str, verifier: &str) -> String {
    format!(
        "grant_type=authorization_code&code={code}&redirect_uri=http://127.0.0.1/cb&client_id={client_id}&code_verifier={verifier}&resource={RESOURCE}"
    )
}

/// Refresh grant for `client_id`.
pub async fn refresh(
    app: &axum::Router,
    client_id: &str,
    refresh_token: &str,
) -> axum::response::Response {
    post_form(
        app,
        "/oauth/token",
        format!("grant_type=refresh_token&refresh_token={refresh_token}&client_id={client_id}"),
    )
    .await
}

/// RFC 7009 revocation.
pub async fn revoke(app: &axum::Router, token: &str) -> axum::response::Response {
    post_form(app, "/oauth/revoke", format!("token={token}")).await
}

/// Full flow to a token pair for a fresh client; returns `(client_id, access, refresh)`.
pub async fn obtain_pair(app: &axum::Router) -> (String, String, String) {
    let client_id = register_client(app, "http://127.0.0.1/cb").await;
    let verifier = "pkce-verifier-plain-43-chars-minimum-ok";
    let code = authorize_and_consent(app, &client_id, &s256(verifier), &jwt_for(USER)).await;
    let res = exchange_code(app, &code_grant_body(&code, &client_id, verifier)).await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    (
        client_id,
        body["access_token"].as_str().unwrap().to_string(),
        body["refresh_token"].as_str().unwrap().to_string(),
    )
}
