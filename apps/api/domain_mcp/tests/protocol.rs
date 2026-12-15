//! Streamable HTTP test client: axum `oneshot` JSON-RPC 2025-03-26.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use domain_auth::oauth::migrations as oauth_migrations;
use domain_auth::oauth::store;
use domain_auth::oauth_secrets::{generate_secret, oauth_key_from_env};
use domain_auth::DomainAuthService;
use domain_interface::DomainService;
use domain_interface::DomainContext;
use domain_mcp::config::McpConfig;
use domain_mcp::credentials::{hmac_key_from_env, issue};
use domain_mcp::migrations;
use domain_mcp::protocol::mcp_post;
use http_body_util::BodyExt;
use jsonwebtoken::{encode, EncodingKey, Header};
use sea_orm::DatabaseConnection;
use serde_json::{json, Value};
use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};
use tower::ServiceExt;
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

const OAUTH_KEY: &str = "oauth-secret-key-32-bytes-minimum!";
const LEGACY: &str = "mcp-credential-hmac-key-32b-min!!";
const JWT: &str = "gotrue-jwt-secret-not-oauth-key!!";
const ISSUER: &str = "http://127.0.0.1:8989";
const RESOURCE: &str = "http://127.0.0.1:8989/mcp";
const USER: &str = "11111111-1111-1111-1111-111111111111";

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

fn set_env() {
    std::env::set_var("OAUTH_ISSUER", ISSUER);
    std::env::set_var("OAUTH_SECRET_KEY", OAUTH_KEY);
    std::env::set_var("MCP_CREDENTIAL_HMAC_KEY", LEGACY);
    std::env::set_var("SUPABASE_JWT_SECRET", JWT);
    std::env::set_var("MCP_RESOURCE_URL", RESOURCE);
}

async fn db() -> DatabaseConnection {
    let space = setup_test_space().await;
    let db = space.postgres.get_database_connection().await;
    migrations::run(&db).await.unwrap();
    oauth_migrations::run(&db).await.unwrap();
    std::mem::forget(space);
    db
}

fn ctx(conn: DatabaseConnection) -> DomainContext {
    DomainContext {
        conn: Arc::new(conn),
        graphql_immutable: schema(),
        graphql_mutable: schema(),
    }
}

fn mcp_config() -> axum::Extension<Arc<McpConfig>> {
    axum::Extension(Arc::new(McpConfig::from_env().unwrap()))
}

async fn app(conn: DatabaseConnection) -> axum::Router {
    let ctx = ctx(conn);
    axum::Router::new()
        .route("/mcp", axum::routing::post(mcp_post))
        .layer(mcp_config())
        .with_state(ctx)
}

async fn app_with_oauth(conn: DatabaseConnection) -> axum::Router {
    let ctx = ctx(conn);
    let mut app = axum::Router::new()
        .route("/mcp", axum::routing::post(mcp_post))
        .layer(mcp_config());
    for r in DomainAuthService::new().register_routes(&ctx) {
        app = app.merge(r.router);
    }
    app.with_state(ctx)
}

async fn json_body(res: axum::response::Response) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(json!({}))
}

fn grant() -> store::TokenGrant<'static> {
    store::TokenGrant {
        client_id: "test-client",
        sub: USER,
        resource: RESOURCE,
        scope: "mcp:read",
    }
}

fn init_body() -> String {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name":"t","version":"0"} }
    })
    .to_string()
}

async fn mock_writer() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_regex(r"/auth/v1/admin/users/.*"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": USER,
            "deleted_at": null,
            "banned_until": null,
            "app_metadata": { "roles": ["my-headless-cms-writer"] }
        })))
        .mount(&server)
        .await;
    std::env::set_var("SUPABASE_URL", server.uri());
    std::env::set_var("SUPABASE_INTERNAL_URL", server.uri());
    std::env::set_var("SUPABASE_SERVICE_ROLE_KEY", "service");
    server
}

#[tokio::test]
async fn initialize_requires_bearer_and_sends_www_authenticate() {
    set_env();
    let app = app(db().await).await;
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .body(Body::from(init_body()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let www = res
        .headers()
        .get("www-authenticate")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(www.contains("resource_metadata="));
    assert!(www.contains("oauth-protected-resource/mcp"));
    let body = json_body(res).await;
    assert!(body.get("result").is_none());

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", "Bearer not-a-valid-token")
                .body(Body::from(init_body()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn gotrue_jwt_is_rejected() {
    set_env();
    let app = app(db().await).await;
    let jwt = encode(
        &Header::default(),
        &json!({
            "sub": USER,
            "aud": "authenticated",
            "role": "authenticated",
            "exp": 4102444800i64,
            "iat": 1700000000i64
        }),
        &EncodingKey::from_secret(JWT.as_bytes()),
    )
    .unwrap();
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {jwt}"))
                .body(Body::from(init_body()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let body = json_body(res).await;
    assert!(body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("gotrue jwt"));
}

#[tokio::test]
async fn oauth_and_legacy_bearers_work_and_revoke_blocks() {
    set_env();
    let _roles = mock_writer().await;
    let conn = db().await;
    let key = oauth_key_from_env().unwrap();
    let access = generate_secret().unwrap();
    store::insert_access(&conn, &key, &access, &grant())
        .await
        .unwrap();
    let hmac = hmac_key_from_env().unwrap();
    let issued = issue(&conn, &hmac, USER, RESOURCE).await.unwrap();
    let app = app(conn.clone()).await;

    let log_buf = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    #[derive(Clone)]
    struct Capture(std::sync::Arc<std::sync::Mutex<String>>);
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
    let subscriber = tracing_subscriber::fmt()
        .with_writer(Capture(log_buf.clone()))
        .with_max_level(tracing::Level::INFO)
        .finish();
    let _log = tracing::subscriber::set_default(subscriber);

    let tools = json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}).to_string();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {access}"))
                .body(Body::from(tools.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    assert!(body["result"]["tools"].is_array());
    let logs = log_buf.lock().unwrap().clone();
    assert!(logs.contains("mcp request"));
    assert!(logs.contains(USER));
    assert!(!logs.contains(&access));

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {}", issued.plaintext))
                .body(Body::from(tools.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    store::revoke_presented(&conn, &key, &access).await.unwrap();
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {access}"))
                .body(Body::from(tools))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn http_revoke_then_mcp_is_unauthorized() {
    set_env();
    let _roles = mock_writer().await;
    let conn = db().await;
    let key = oauth_key_from_env().unwrap();
    let access = generate_secret().unwrap();
    store::insert_access(&conn, &key, &access, &grant())
        .await
        .unwrap();
    let app = app_with_oauth(conn).await;
    let tools = json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}).to_string();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {access}"))
                .body(Body::from(tools.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/revoke")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!("token={access}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {access}"))
                .body(Body::from(tools))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[test]
fn mutation_gate_defaults_closed_and_rejects_unapproved_configuration() {
    use domain_mcp::auth::mutation_policy;
    assert_eq!(mutation_policy(None), Ok(false));
    assert_eq!(mutation_policy(Some("false")), Ok(false));
    assert_eq!(mutation_policy(Some("true")), Ok(true));
    assert!(mutation_policy(Some("invalid")).is_err());
    assert!(mutation_policy(Some("")).is_err());
}

#[test]
fn tools_catalog_omits_image_generation() {
    let tools = domain_mcp::tools::catalog();
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect();
    assert!(!names.iter().any(|n| n.contains("image") || n.contains("generat")));
}
