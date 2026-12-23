//! Streamable HTTP test client: axum `oneshot` JSON-RPC 2025-03-26.

mod client_parser;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use domain_auth::oauth::migrations as oauth_migrations;
use domain_auth::oauth_secrets::{generate_secret, oauth_key_from_env};
use domain_auth::testing as store;
use domain_auth::DomainAuthService;
use domain_interface::DomainContext;
use domain_interface::DomainService;
use domain_mcp::api::mcp::mcp_post;
use domain_mcp::domain::config::hmac_key_from_env;
use domain_mcp::domain::config::McpConfig;
use domain_mcp::infra::credential_store::issue;
use domain_mcp::migrations;
use http_body_util::BodyExt;
use jsonwebtoken::{encode, EncodingKey, Header};
use sea_orm::{DatabaseConnection, EntityTrait, PaginatorTrait};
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

/// Tests share process env (`SUPABASE_URL` points at each test's role mock, and the
/// role lookup reads it per call), so every async test holds this lock for its whole run.
static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
    space.keep_until_exit();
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
    let _env = ENV.lock().await;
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
    assert!(www.contains("scope=\"mcp:read\""));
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
    let _env = ENV.lock().await;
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
        &EncodingKey::from_secret(JWT.as_bytes()).unwrap(),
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
    let _env = ENV.lock().await;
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
            self.0
                .lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(buf));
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
    // Other test threads may have cached the callsite's interest as "never"
    // (no subscriber there); recompute it now that this thread has one.
    tracing::callsite::rebuild_interest_cache();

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
    let _env = ENV.lock().await;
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
    use domain_mcp::domain::policy::mutation_policy;
    assert_eq!(mutation_policy(None), Ok(false));
    assert_eq!(mutation_policy(Some("false")), Ok(false));
    assert_eq!(mutation_policy(Some("true")), Ok(true));
    assert!(mutation_policy(Some("invalid")).is_err());
    assert!(mutation_policy(Some("")).is_err());
}

#[test]
fn tools_catalog_omits_image_generation() {
    let tools = domain_mcp::handlers::tools::catalog();
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect();
    assert!(!names
        .iter()
        .any(|n| n.contains("image") || n.contains("generat")));
    assert!(!names.iter().any(|n| n.contains("confirm")));
}

#[test]
fn grant_is_mcp_read_only() {
    assert_eq!(grant().scope, "mcp:read");
}

fn set_mutations_flag(value: Option<&str>) -> Option<String> {
    let previous = std::env::var("MCP_MUTATIONS_ENABLED").ok();
    match value {
        Some(v) => std::env::set_var("MCP_MUTATIONS_ENABLED", v),
        None => std::env::remove_var("MCP_MUTATIONS_ENABLED"),
    }
    previous
}

fn restore_mutations_flag(previous: Option<String>) {
    match previous {
        Some(v) => std::env::set_var("MCP_MUTATIONS_ENABLED", v),
        None => std::env::remove_var("MCP_MUTATIONS_ENABLED"),
    }
}

/// Sets `MCP_MUTATIONS_ENABLED` and restores the previous value on drop, also when an assertion fails.
/// Hold the `ENV` lock for the guard's whole lifetime.
struct FlagGuard(Option<String>);

impl FlagGuard {
    fn set(value: Option<&str>) -> Self {
        Self(set_mutations_flag(value))
    }
}

impl Drop for FlagGuard {
    fn drop(&mut self) {
        restore_mutations_flag(self.0.take());
    }
}

fn tool_call(name: &str, arguments: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments }
    })
    .to_string()
}

async fn mock_roles(roles: Vec<&str>) -> MockServer {
    let server = MockServer::start().await;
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

async fn oneshot_tool(
    app: &axum::Router,
    token: &str,
    name: &str,
    arguments: Value,
) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(tool_call(name, arguments)))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn count_posts(conn: &DatabaseConnection) -> u64 {
    domain_posts::entities::posts::Entity::find()
        .count(conn)
        .await
        .unwrap()
}

async fn count_tags(conn: &DatabaseConnection) -> u64 {
    domain_posts::entities::tags::Entity::find()
        .count(conn)
        .await
        .unwrap()
}

async fn count_categories(conn: &DatabaseConnection) -> u64 {
    domain_posts::entities::categories::Entity::find()
        .count(conn)
        .await
        .unwrap()
}

fn result_text(body: &Value) -> &str {
    body["result"]["content"][0]["text"].as_str().unwrap_or("")
}

#[tokio::test]
async fn mutating_tools_succeed_when_flag_true_for_writer() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    set_env();
    let _roles = mock_writer().await;
    let conn = db().await;
    let key = oauth_key_from_env().unwrap();
    let access = generate_secret().unwrap();
    store::insert_access(&conn, &key, &access, &grant())
        .await
        .unwrap();
    let app = app(conn.clone()).await;

    let cat = oneshot_tool(
        &app,
        &access,
        "create_category",
        json!({"displayName": "MCP Blog", "categoryType": "Blog"}),
    )
    .await;
    assert_eq!(cat.status(), StatusCode::OK);
    let cat_body = json_body(cat).await;
    assert_eq!(cat_body["result"]["isError"], false);
    let category_id = result_text(&cat_body).to_string();
    assert!(!category_id.is_empty());

    let created = oneshot_tool(
        &app,
        &access,
        "create_post",
        json!({
            "title": "MCP draft",
            "content": "hello",
            "contentFormat": "markdown",
            "published": false,
            "thumbnailPaths": [],
            "categoryId": category_id
        }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::OK);
    let created_body = json_body(created).await;
    assert_eq!(created_body["result"]["isError"], false);
    let post_id = result_text(&created_body).to_string();

    let edited = oneshot_tool(
        &app,
        &access,
        "edit_post",
        json!({
            "id": post_id,
            "title": "MCP edited",
            "content": "hello edited",
            "contentFormat": "markdown",
            "published": false,
            "thumbnailPaths": [],
            "categoryId": category_id,
            "rowVersion": 1
        }),
    )
    .await;
    assert_eq!(edited.status(), StatusCode::OK);
    let edited_body = json_body(edited).await;
    assert_eq!(edited_body["result"]["isError"], false);

    let published = oneshot_tool(&app, &access, "publish_post", json!({"id": post_id})).await;
    assert_eq!(published.status(), StatusCode::OK);
    let published_body = json_body(published).await;
    assert_eq!(published_body["result"]["isError"], false);
    let post =
        domain_posts::entities::posts::Entity::find_by_id(uuid::Uuid::parse_str(&post_id).unwrap())
            .one(&conn)
            .await
            .unwrap()
            .unwrap();
    assert!(post.published);

    let tag = oneshot_tool(&app, &access, "create_tag", json!({"name": "mcp-tag"})).await;
    assert_eq!(tag.status(), StatusCode::OK);
    let tag_body = json_body(tag).await;
    assert_eq!(tag_body["result"]["isError"], false);
    let tag_id = result_text(&tag_body).to_string();

    let renamed = oneshot_tool(
        &app,
        &access,
        "rename_tag",
        json!({"id": tag_id, "name": "mcp-tag-renamed"}),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    assert_eq!(json_body(renamed).await["result"]["isError"], false);

    let cat_edit = oneshot_tool(
        &app,
        &access,
        "edit_category",
        json!({
            "id": category_id,
            "displayName": "MCP Blog 2",
            "categoryType": "Blog",
            "rowVersion": 1
        }),
    )
    .await;
    assert_eq!(cat_edit.status(), StatusCode::OK);
    assert_eq!(json_body(cat_edit).await["result"]["isError"], false);

    // Read tools return real data.
    let listed =
        json_body(oneshot_tool(&app, &access, "list_posts", json!({"limit": 5})).await).await;
    assert_eq!(listed["result"]["isError"], false);
    let page: Value = serde_json::from_str(result_text(&listed)).unwrap();
    assert!(page["posts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["id"] == post_id.as_str()));

    let cats = json_body(oneshot_tool(&app, &access, "list_categories", json!({})).await).await;
    let cats: Value = serde_json::from_str(result_text(&cats)).unwrap();
    assert!(cats
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["id"] == category_id.as_str()));

    // Tags assigned by id only; a later partial edit keeps them.
    let assigned = json_body(
        oneshot_tool(
            &app,
            &access,
            "assign_tags_to_post",
            json!({"id": post_id, "tagNames": ["alpha"]}),
        )
        .await,
    )
    .await;
    assert_eq!(assigned["result"]["isError"], false, "{assigned}");
    let partial = json_body(
        oneshot_tool(
            &app,
            &access,
            "edit_post",
            json!({"id": post_id, "title": "Partial"}),
        )
        .await,
    )
    .await;
    assert_eq!(partial["result"]["isError"], false, "{partial}");
    let got =
        json_body(oneshot_tool(&app, &access, "get_post", json!({"id": post_id})).await).await;
    let got: Value = serde_json::from_str(result_text(&got)).unwrap();
    assert_eq!(got["title"], "Partial");
    assert_eq!(got["tagNames"], json!(["alpha"]));
    assert_eq!(got["published"], true);

    let cat_tags = json_body(
        oneshot_tool(
            &app,
            &access,
            "assign_tags_to_category",
            json!({"id": category_id, "tagNames": ["beta"]}),
        )
        .await,
    )
    .await;
    assert_eq!(cat_tags["result"]["isError"], false, "{cat_tags}");
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn create_post_fail_closed_when_flag_false() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("false"));
    set_env();
    let _roles = mock_writer().await;
    let conn = db().await;
    let key = oauth_key_from_env().unwrap();
    let access = generate_secret().unwrap();
    store::insert_access(&conn, &key, &access, &grant())
        .await
        .unwrap();
    let app = app(conn.clone()).await;
    let before = count_posts(&conn).await;
    let res = oneshot_tool(
        &app,
        &access,
        "create_post",
        json!({
            "title": "should not persist",
            "content": "x",
            "published": false,
            "thumbnailPaths": [],
            "categoryId": "00000000-0000-0000-0000-000000000001"
        }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    assert_eq!(body["result"]["isError"], true);
    assert!(result_text(&body).contains("MUTATIONS_FAIL_CLOSED"));
    assert_eq!(count_posts(&conn).await, before);
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn mutating_call_without_bearer_is_unauthorized() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    set_env();
    let conn = db().await;
    let before = count_posts(&conn).await;
    let app = app(conn.clone()).await;
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .body(Body::from(tool_call(
                    "create_post",
                    json!({"title": "no auth"}),
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    assert!(res.headers().get("www-authenticate").is_some());
    assert_eq!(count_posts(&conn).await, before);
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn mutating_call_with_revoked_token_is_unauthorized() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    set_env();
    let _roles = mock_writer().await;
    let conn = db().await;
    let key = oauth_key_from_env().unwrap();
    let access = generate_secret().unwrap();
    store::insert_access(&conn, &key, &access, &grant())
        .await
        .unwrap();
    store::revoke_presented(&conn, &key, &access).await.unwrap();
    let before = count_posts(&conn).await;
    let app = app(conn.clone()).await;
    let res = oneshot_tool(&app, &access, "create_post", json!({"title": "revoked"})).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(count_posts(&conn).await, before);
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn mutating_call_without_writer_or_admin_is_denied() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    set_env();
    let _roles = mock_roles(vec!["authenticated"]).await;
    let conn = db().await;
    let key = oauth_key_from_env().unwrap();
    let access = generate_secret().unwrap();
    store::insert_access(&conn, &key, &access, &grant())
        .await
        .unwrap();
    let before = count_posts(&conn).await;
    let app = app(conn.clone()).await;
    let res = oneshot_tool(&app, &access, "create_post", json!({"title": "reader"})).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(count_posts(&conn).await, before);
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn invalid_mutating_args_are_validation_or_domain_without_write() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    set_env();
    let _roles = mock_writer().await;
    let conn = db().await;
    let key = oauth_key_from_env().unwrap();
    let access = generate_secret().unwrap();
    store::insert_access(&conn, &key, &access, &grant())
        .await
        .unwrap();
    let app = app(conn.clone()).await;
    let posts_before = count_posts(&conn).await;
    let tags_before = count_tags(&conn).await;
    let cats_before = count_categories(&conn).await;

    let missing = oneshot_tool(&app, &access, "create_post", json!({})).await;
    assert_eq!(missing.status(), StatusCode::OK);
    let missing_body = json_body(missing).await;
    assert_eq!(missing_body["result"]["isError"], true);
    assert!(result_text(&missing_body).contains("VALIDATION"));

    let bad_id = oneshot_tool(
        &app,
        &access,
        "edit_post",
        json!({
            "id": "00000000-0000-0000-0000-000000000099",
            "title": "nope",
            "content": "x",
            "published": false,
            "thumbnailPaths": [],
            "categoryId": "00000000-0000-0000-0000-000000000099",
            "rowVersion": 1
        }),
    )
    .await;
    assert_eq!(bad_id.status(), StatusCode::OK);
    let bad_body = json_body(bad_id).await;
    assert_eq!(bad_body["result"]["isError"], true);
    let text = result_text(&bad_body);
    assert!(text.contains("VALIDATION") || text.contains("DOMAIN"));

    assert_eq!(count_posts(&conn).await, posts_before);
    assert_eq!(count_tags(&conn).await, tags_before);
    assert_eq!(count_categories(&conn).await, cats_before);
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn credentials_list_carries_created_at() {
    let _env = ENV.lock().await;
    set_env();
    let conn = db().await;
    let issued = issue(
        &conn,
        &hmac_key_from_env().unwrap(),
        USER,
        "http://127.0.0.1:8989/mcp",
    )
    .await
    .unwrap();
    let ctx = ctx(conn);
    let actor = domain_interface::AuthenticatedActor {
        user_id: USER.to_string(),
        email: None,
        primary_role: "authenticated".to_string(),
        app_roles: vec![],
    };
    let mut app = axum::Router::new();
    for r in domain_mcp::DomainMcpService::new().register_routes(&ctx) {
        if r.mount == domain_interface::Mount::Protected {
            app = app.merge(r.router);
        }
    }
    let app = app.layer(axum::Extension(actor)).with_state(ctx);
    let res = app
        .oneshot(
            Request::builder()
                .uri("/mcp/credentials")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let rows = json_body(res).await;
    assert_eq!(rows[0]["id"], issued.id.to_string());
    assert!(rows[0]["createdAt"].is_string(), "{rows}");
}

// ---- get_post detail, save_post_translation ----

/// Writer-or-other-role caller with a valid OAuth access token. Set the mutations flag
/// before calling: `McpConfig` reads it when the app is built.
async fn tool_setup(roles: Vec<&str>) -> (MockServer, DatabaseConnection, axum::Router, String) {
    set_env();
    let mock = mock_roles(roles).await;
    let conn = db().await;
    let key = oauth_key_from_env().unwrap();
    let access = generate_secret().unwrap();
    store::insert_access(&conn, &key, &access, &grant())
        .await
        .unwrap();
    let app = app(conn.clone()).await;
    (mock, conn, app, access)
}

const WRITER: &str = "my-headless-cms-writer";

async fn seed_post(conn: &DatabaseConnection) -> uuid::Uuid {
    use domain_posts::entities::{categories, posts, sea_orm_active_enums::CategoryType};
    use sea_orm::{ActiveModelTrait, Set};
    let now: chrono::DateTime<chrono::FixedOffset> = chrono::Utc::now().into();
    let category_id = uuid::Uuid::new_v4();
    categories::ActiveModel {
        id: Set(category_id),
        display_name: Set(format!("Cat {category_id}")),
        slug: Set(format!("cat-{category_id}")),
        category_type: Set(CategoryType::Blog),
        created_by: Set("test".into()),
        created_at: Set(now),
        last_modified_by: Set(None),
        last_modified_at: Set(None),
        parent_id: Set(None),
        row_version: Set(1),
    }
    .insert(conn)
    .await
    .unwrap();
    let id = uuid::Uuid::new_v4();
    posts::ActiveModel {
        id: Set(id),
        title: Set("Hello".into()),
        preview_content: Set(Some("Short hello".into())),
        content: Set("Hello world".into()),
        content_format: Set("html".into()),
        thumbnail_paths: Set(vec![]),
        slug: Set(format!("hello-{id}")),
        published: Set(false),
        created_by: Set("test".into()),
        created_at: Set(now),
        last_modified_by: Set(None),
        last_modified_at: Set(None),
        category_id: Set(category_id),
        row_version: Set(1),
    }
    .insert(conn)
    .await
    .unwrap();
    id
}

async fn seed_translation(conn: &DatabaseConnection, post_id: uuid::Uuid, lang: &str) {
    use domain_posts::entities::post_translations;
    use sea_orm::{ActiveModelTrait, Set};
    post_translations::ActiveModel {
        id: Set(uuid::Uuid::new_v4()),
        post_id: Set(post_id),
        language_code: Set(lang.into()),
        title: Set(format!("{lang} title")),
        slug: Set(format!("{lang}-{post_id}")),
        preview_content: Set(format!("{lang} preview")),
        content: Set(format!("{lang} content body")),
        content_format: Set("html".into()),
    }
    .insert(conn)
    .await
    .unwrap();
}

async fn call_json(
    app: &axum::Router,
    token: &str,
    name: &str,
    args: Value,
) -> (StatusCode, Value) {
    let res = oneshot_tool(app, token, name, args).await;
    (res.status(), json_body(res).await)
}

fn result_json(body: &Value) -> Value {
    serde_json::from_str(result_text(body)).unwrap_or(Value::Null)
}

#[tokio::test]
async fn tools_catalog_lists_translation_tools() {
    let _guard = ENV.lock().await;
    // The mutation gate runs before the unknown-tool arm, so enable mutations to reach it.
    let previous = set_mutations_flag(Some("true"));
    let (_m, _conn, app, access) = tool_setup(vec![WRITER]).await;
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {access}"))
                .body(Body::from(list))
                .unwrap(),
        )
        .await
        .unwrap();
    let body = json_body(res).await;
    let tools = body["result"]["tools"].as_array().unwrap();
    let find = |n: &str| tools.iter().find(|t| t["name"] == n).cloned();
    assert_eq!(tools.len(), 13);
    assert!(find("translate_post").is_none());
    assert!(find("get_translation_job").is_none());
    let save = find("save_post_translation").unwrap();
    assert_eq!(
        save["inputSchema"]["required"],
        json!(["id", "language", "title", "content", "contentFormat"])
    );
    let save_props = &save["inputSchema"]["properties"];
    assert!(save_props.get("previewContent").is_some());
    assert!(save_props.get("actor_email").is_none());
    let get_post_props = &find("get_post").unwrap()["inputSchema"]["properties"];
    assert!(get_post_props.get("language").is_some());
    assert!(get_post_props.get("includeContent").is_some());

    let (_, removed) = call_json(
        &app,
        &access,
        "translate_post",
        json!({"id": uuid::Uuid::new_v4(), "language": "de"}),
    )
    .await;
    assert_eq!(removed["result"]["isError"], true, "{removed}");
    assert!(
        result_text(&removed).starts_with("UNKNOWN_TOOL"),
        "{removed}"
    );
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn get_post_returns_translations_and_available_languages() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "vi").await;
    seed_translation(&conn, id, "de").await;
    let (status, body) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["isError"], false, "{body}");
    let post = result_json(&body);
    assert_eq!(post["content"], "Hello world");
    let ts = post["translations"].as_array().unwrap();
    assert_eq!(ts.len(), 2);
    for t in ts {
        for f in ["languageCode", "title", "slug", "previewContent", "content"] {
            assert!(t.get(f).is_some(), "missing {f} in {t}");
        }
    }
    assert_eq!(post["availableLanguages"], json!(["de", "vi"]));
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn get_post_with_language_returns_only_that_translation() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    seed_translation(&conn, id, "vi").await;
    let (_, body) = call_json(
        &app,
        &access,
        "get_post",
        json!({"id": id, "language": "DE"}),
    )
    .await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    let text = result_text(&body);
    let post = result_json(&body);
    assert_eq!(post["translation"]["languageCode"], "de");
    assert_eq!(post["translation"]["title"], "de title");
    assert_eq!(post["translation"]["previewContent"], "de preview");
    assert_eq!(post["translation"]["content"], "de content body");
    assert!(!text.contains("vi content body"));
    assert!(!text.contains("\"translations\""));
    assert!(post.get("content").is_none());
    assert_eq!(post["availableLanguages"], json!(["de", "vi"]));
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn get_post_with_unknown_language_is_language_not_found() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    seed_translation(&conn, id, "vi").await;
    let (status, body) = call_json(
        &app,
        &access,
        "get_post",
        json!({"id": id, "language": "fr"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["isError"], true);
    let text = result_text(&body);
    assert!(text.starts_with("LANGUAGE_NOT_FOUND"), "{text}");
    assert!(text.contains("de") && text.contains("vi"), "{text}");
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn get_post_include_content_false_omits_bodies() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    seed_translation(&conn, id, "vi").await;
    let (_, body) = call_json(
        &app,
        &access,
        "get_post",
        json!({"id": id, "includeContent": false}),
    )
    .await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    let post = result_json(&body);
    assert_eq!(post["contentOmitted"], true);
    assert!(post.get("content").is_none());
    assert_eq!(post["title"], "Hello");
    assert_eq!(post["previewContent"], "Short hello");
    for t in post["translations"].as_array().unwrap() {
        assert!(t.get("content").is_none(), "{t}");
        assert!(t.get("previewContent").is_some(), "{t}");
    }
    restore_mutations_flag(previous);
}

/// One `get_post` call must always answer with a non-empty text result, never `{}` or nothing.
/// Each case: (label, arguments, expected error-code prefix or None for success).
async fn assert_get_post_answers(
    app: &axum::Router,
    token: &str,
    label: &str,
    args: Value,
    expected_error: Option<&str>,
) {
    let (status, body) = call_json(app, token, "get_post", args).await;
    assert_eq!(status, StatusCode::OK, "{label}: {body}");
    let text = result_text(&body);
    assert!(!text.is_empty(), "{label}: empty result text: {body}");
    assert_ne!(text, "{}", "{label}: {body}");
    match expected_error {
        Some(code) => {
            assert_eq!(body["result"]["isError"], true, "{label}: {body}");
            assert!(text.starts_with(code), "{label}: {text}");
            let (prefix, rest) = text.split_once(": ").unwrap_or(("", text));
            assert!(
                !prefix.is_empty() && prefix.chars().all(|c| c.is_ascii_uppercase() || c == '_'),
                "{label}: bad code prefix in {text}"
            );
            assert!(rest.contains(" Next step: "), "{label}: {text}");
        }
        None => {
            assert_eq!(body["result"]["isError"], false, "{label}: {body}");
            assert!(result_json(&body).get("id").is_some(), "{label}: {text}");
        }
    }
}

#[tokio::test]
async fn get_post_never_returns_empty_result() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    let cases = [
        ("default", json!({"id": id}), None),
        ("language", json!({"id": id, "language": "de"}), None),
        (
            "no content",
            json!({"id": id, "includeContent": false}),
            None,
        ),
        (
            "language and no content",
            json!({"id": id, "language": "de", "includeContent": false}),
            None,
        ),
        (
            "unknown language",
            json!({"id": id, "language": "fr"}),
            Some("LANGUAGE_NOT_FOUND"),
        ),
        ("missing id", json!({}), Some("VALIDATION")),
        ("bad id", json!({"id": "not-a-uuid"}), Some("VALIDATION")),
        (
            "unknown post",
            json!({"id": uuid::Uuid::new_v4()}),
            Some("NOT_FOUND"),
        ),
        (
            "language not a string",
            json!({"id": id, "language": 5}),
            Some("VALIDATION"),
        ),
        (
            "includeContent not a boolean",
            json!({"id": id, "includeContent": "false"}),
            Some("VALIDATION"),
        ),
        (
            "no translations",
            json!({"id": id, "includeTranslations": false}),
            None,
        ),
        (
            "includeTranslations not a boolean",
            json!({"id": id, "includeTranslations": "no"}),
            Some("VALIDATION"),
        ),
    ];
    for (label, args, expected) in cases {
        assert_get_post_answers(&app, &access, label, args, expected).await;
    }
    restore_mutations_flag(previous);
}

fn sorted_keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

#[tokio::test]
async fn get_post_include_content_false_has_pinned_shape() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    let (_, body) = call_json(
        &app,
        &access,
        "get_post",
        json!({"id": id, "includeContent": false}),
    )
    .await;
    let post = result_json(&body);
    let (_, full) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    let full_json = result_json(&full);
    let mut expected = sorted_keys(&full_json);
    expected.retain(|k| k != "content");
    expected.push("contentOmitted".into());
    expected.sort();
    assert_eq!(sorted_keys(&post), expected, "{post}");
    assert_eq!(post["contentOmitted"], true);
    assert_eq!(post["availableLanguages"], json!(["de"]));
    let mut expected_translation = sorted_keys(&full_json["translations"][0]);
    expected_translation.retain(|k| k != "content");
    assert_eq!(
        sorted_keys(&post["translations"][0]),
        expected_translation,
        "{post}"
    );
    assert!(post["translations"][0].get("content").is_none());
    assert!(post["translations"][0].get("previewContent").is_some());
    assert!(full_json.get("contentOmitted").is_none());
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn get_post_language_include_content_false_has_pinned_shape() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    seed_translation(&conn, id, "vi").await;
    let (_, body) = call_json(
        &app,
        &access,
        "get_post",
        json!({"id": id, "language": "de", "includeContent": false}),
    )
    .await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    let post = result_json(&body);
    assert_eq!(post["contentOmitted"], true);
    assert!(post.get("content").is_none());
    assert!(post.get("translations").is_none());
    assert_eq!(post["availableLanguages"], json!(["de", "vi"]));
    assert_eq!(
        sorted_keys(&post["translation"]),
        [
            "contentFormat",
            "languageCode",
            "previewContent",
            "slug",
            "title"
        ]
    );
    assert_eq!(post["translation"]["languageCode"], "de");
    restore_mutations_flag(previous);
}

const LONG_BODY_MIN_CHARS: usize = 40_000;
const LONG_POST_TITLE: &str = "A Practical Clean Architecture for Go Web APIs";
const LONG_POST_TAGS: [&str; 5] = [
    "Go",
    "Web API",
    "Clean Architecture",
    "Microservices",
    "Tutorial",
];

fn slugify(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// HTML of at least `LONG_BODY_MIN_CHARS` chars with code blocks, braces, backslashes, quotes,
/// tabs, Vietnamese text and emoji. Deterministic: `salt` only labels the sections.
fn long_html_body(salt: &str) -> String {
    let section = |n: usize| {
        format!(
            "<h2>{salt} phần {n}: Xin chào thế giới \u{1F680}</h2>\n\
             <p>Đây là đoạn văn \"tiếng Việt\" với đường dẫn C:\\temp\\{n} và emoji \u{1F600}.</p>\n\
             <pre><code class=\"language-go\">func main() {{\n\tfmt.Println(\"hi \\n {n}\")\n\tif x := map[string]int{{}}; len(x) == 0 {{\n\t\treturn\n\t}}\n}}\n</code></pre>\n"
        )
    };
    let mut body = String::new();
    let mut n = 0;
    while body.chars().count() < LONG_BODY_MIN_CHARS {
        n += 1;
        body.push_str(&section(n));
    }
    body
}

async fn seed_long_post(conn: &DatabaseConnection) -> (uuid::Uuid, String) {
    use domain_posts::entities::{post_tags, posts, tags};
    use sea_orm::{ActiveModelTrait, Set};
    let source = long_html_body("source");
    let id = seed_html_post(conn, &source).await;
    let now: chrono::DateTime<chrono::FixedOffset> = chrono::Utc::now().into();
    posts::ActiveModel {
        id: Set(id),
        title: Set(LONG_POST_TITLE.into()),
        published: Set(true),
        row_version: Set(4),
        ..Default::default()
    }
    .update(conn)
    .await
    .unwrap();
    for name in LONG_POST_TAGS {
        let tag_id = uuid::Uuid::new_v4();
        tags::ActiveModel {
            id: Set(tag_id),
            name: Set(format!("{name}-{tag_id}")),
            slug: Set(format!("{}-{tag_id}", slugify(name))),
            created_by: Set("test".into()),
            created_at: Set(now),
            last_modified_by: Set(None),
            last_modified_at: Set(None),
        }
        .insert(conn)
        .await
        .unwrap();
        post_tags::ActiveModel {
            post_id: Set(id),
            tag_id: Set(tag_id),
        }
        .insert(conn)
        .await
        .unwrap();
    }
    for lang in ["vi", "de"] {
        seed_translation(conn, id, lang).await;
        set_translation_content(conn, id, lang, long_html_body(lang)).await;
    }
    (id, source)
}

async fn set_translation_content(
    conn: &DatabaseConnection,
    post_id: uuid::Uuid,
    lang: &str,
    content: String,
) {
    use domain_posts::entities::post_translations::{ActiveModel, Entity};
    use sea_orm::{ActiveModelTrait, ColumnTrait, QueryFilter, Set};
    let row = Entity::find()
        .filter(domain_posts::entities::post_translations::Column::PostId.eq(post_id))
        .filter(domain_posts::entities::post_translations::Column::LanguageCode.eq(lang))
        .one(conn)
        .await
        .unwrap()
        .unwrap();
    ActiveModel {
        id: Set(row.id),
        content: Set(content),
        ..Default::default()
    }
    .update(conn)
    .await
    .unwrap();
}

#[tokio::test]
async fn get_post_long_real_size_post_returns_full_body() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let (id, source) = seed_long_post(&conn).await;
    let (status, body) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["isError"], false, "isError");
    let text = result_text(&body);
    // E6 input: measured size of the result text for the plan's Diagnosis table.
    eprintln!(
        "E6 get_post result text: {} bytes, source content {} chars",
        text.len(),
        source.chars().count()
    );
    assert!(source.chars().count() >= LONG_BODY_MIN_CHARS);
    let post = result_json(&body);
    assert_eq!(post["content"], source.as_str());
    assert_eq!(post["rowVersion"], 4);
    assert_eq!(post["title"], LONG_POST_TITLE);
    assert_eq!(post["published"], true);
    let tag_names = post["tagNames"].as_array().unwrap();
    assert_eq!(tag_names.len(), LONG_POST_TAGS.len());
    assert_eq!(post["availableLanguages"], json!(["de", "vi"]));
    for t in post["translations"].as_array().unwrap() {
        let lang = t["languageCode"].as_str().unwrap();
        assert_eq!(t["content"], long_html_body(lang).as_str());
    }
    restore_mutations_flag(previous);
}

/// Size of each large-post body in UTF-8 bytes (512 KiB), the AC3 fixture.
const LARGE_BODY_BYTES: usize = 524_288;

/// HTML of at least `body_bytes` UTF-8 bytes holding the characters that break naive
/// transports: braces, backslashes, quotes, tabs, diacritics, Japanese, a 4-byte emoji,
/// `</script>` and U+2028. Deterministic: `tag` only labels the blocks.
fn large_body(tag: &str, body_bytes: usize) -> String {
    let block = |n: usize| {
        format!(
            "<p>{tag} #{n} Xin ch\u{e0}o th\u{1ebf} gi\u{1edb}i, \u{65e5}\u{672c}\u{8a9e}\u{306e}\u{30c6}\u{30b9}\u{30c8} \u{1F680} \"quoted\" C:\\temp\\{n} </script> line\u{2028}sep</p>\n\
             <pre><code class=\"language-go\">func main() {{\n\tx := map[string]int{{}}\n\tfmt.Println(\"a\\n\")\n}}\n</code></pre>\n"
        )
    };
    let mut body = String::new();
    let mut n = 0;
    while body.len() < body_bytes {
        n += 1;
        body.push_str(&block(n));
    }
    body
}

/// A post with a source body and `de`, `ja`, `vi` translations, each `body_bytes` large.
/// Returns the id, the source body and the (language, body) pairs.
async fn seed_large_post(
    conn: &DatabaseConnection,
    body_bytes: usize,
) -> (uuid::Uuid, String, Vec<(&'static str, String)>) {
    let source = large_body("source", body_bytes);
    let id = seed_html_post(conn, &source).await;
    let mut translations = Vec::new();
    for lang in ["de", "vi", "ja"] {
        let body = large_body(lang, body_bytes);
        seed_translation(conn, id, lang).await;
        set_translation_content(conn, id, lang, body.clone()).await;
        translations.push((lang, body));
    }
    (id, source, translations)
}

#[tokio::test]
async fn get_post_large_multilingual_body_returns_every_body_unchanged() {
    // Arrange
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let (id, source, translations) = seed_large_post(&conn, LARGE_BODY_BYTES).await;
    // Act
    let res = oneshot_tool(&app, &access, "get_post", json!({"id": id})).await;
    let status = res.status();
    let content_type = res
        .headers()
        .get("content-type")
        .map(|v| v.to_str().unwrap().to_string());
    let body = json_body(res).await;
    // Assert
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(body["result"]["isError"], false, "isError");
    let text = result_text(&body);
    eprintln!("AC3 get_post result text: {} bytes", text.len());
    assert!(text.len() > LARGE_BODY_BYTES * 4);
    let post = result_json(&body);
    let got = post["content"].as_str().unwrap();
    assert_eq!(got.len(), source.len());
    assert_eq!(got, source);
    assert_eq!(post["availableLanguages"], json!(["de", "ja", "vi"]));
    for t in post["translations"].as_array().unwrap() {
        let lang = t["languageCode"].as_str().unwrap();
        let (_, expected) = translations.iter().find(|(l, _)| *l == lang).unwrap();
        let got = t["content"].as_str().unwrap();
        assert_eq!(got.len(), expected.len(), "{lang}");
        assert_eq!(got, expected, "{lang}");
    }
    restore_mutations_flag(previous);
}

/// Sets `MCP_MAX_RESULT_BYTES` and removes it on drop, also when an assertion fails.
/// Hold the `ENV` lock for the guard's whole lifetime, and create it before `tool_setup`
/// (the limit is read once when the router is built).
struct LimitGuard(Option<String>);

impl LimitGuard {
    fn set(bytes: usize) -> Self {
        let previous = std::env::var("MCP_MAX_RESULT_BYTES").ok();
        std::env::set_var("MCP_MAX_RESULT_BYTES", bytes.to_string());
        Self(previous)
    }
}

impl Drop for LimitGuard {
    fn drop(&mut self) {
        match self.0.take() {
            Some(v) => std::env::set_var("MCP_MAX_RESULT_BYTES", v),
            None => std::env::remove_var("MCP_MAX_RESULT_BYTES"),
        }
    }
}

#[tokio::test]
async fn get_post_over_limit_is_result_too_large_with_part_wise_hint() {
    // Arrange
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let _limit = LimitGuard::set(4096);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, &"BODYMARK ".repeat(1000)).await;
    seed_translation(&conn, id, "de").await;
    seed_translation(&conn, id, "vi").await;
    // Act
    assert_get_post_answers(
        &app,
        &access,
        "over limit",
        json!({"id": id}),
        Some("RESULT_TOO_LARGE"),
    )
    .await;
    let (_, body) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    // Assert
    let text = result_text(&body);
    assert!(
        text.starts_with("RESULT_TOO_LARGE: get_post result is "),
        "{text}"
    );
    assert!(text.contains("limit of 4096 bytes"), "{text}");
    assert!(text.contains("Nothing was truncated"), "{text}");
    assert!(text.contains("includeTranslations:false"), "{text}");
    assert!(text.contains("de, vi"), "{text}");
    assert!(!text.contains("BODYMARK"), "{text}");
    let (_, part) = call_json(
        &app,
        &access,
        "get_post",
        json!({"id": id, "language": "de"}),
    )
    .await;
    assert_eq!(part["result"]["isError"], false, "{part}");
    assert_eq!(
        result_json(&part)["translation"]["content"],
        "de content body"
    );
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn get_post_part_wise_reads_rebuild_every_body() {
    // Arrange
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let (id, source, translations) = seed_large_post(&conn, LARGE_BODY_BYTES).await;
    let (_, full) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    let full_len = result_text(&full).len();
    // Act
    let (_, head) = call_json(
        &app,
        &access,
        "get_post",
        json!({"id": id, "includeTranslations": false}),
    )
    .await;
    // Assert
    assert_eq!(head["result"]["isError"], false, "isError");
    assert!(result_text(&head).len() < full_len);
    let post = result_json(&head);
    assert_eq!(post["content"].as_str().unwrap(), source);
    assert_eq!(post["availableLanguages"], json!(["de", "ja", "vi"]));
    assert!(post.get("translations").is_none());
    for (lang, expected) in translations {
        let (_, part) = call_json(
            &app,
            &access,
            "get_post",
            json!({"id": id, "language": lang}),
        )
        .await;
        assert_eq!(part["result"]["isError"], false, "{lang}");
        assert!(result_text(&part).len() < full_len, "{lang}");
        let got = result_json(&part);
        assert_eq!(
            got["translation"]["content"].as_str().unwrap(),
            expected,
            "{lang}"
        );
    }
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn get_post_default_shape_is_unchanged() {
    // Arrange: mutations on only so the edit_post validation text is reachable.
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    // Act
    let (_, body) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    // Assert
    let post = result_json(&body);
    // Measured on base 4ee2c69. The spec's AC7 list omits `tags`, which base returns.
    let mut expected: Vec<&str> = vec![
        "id",
        "title",
        "previewContent",
        "content",
        "contentFormat",
        "slug",
        "published",
        "categoryId",
        "tags",
        "tagNames",
        "thumbnailPaths",
        "rowVersion",
        "createdAt",
        "createdBy",
        "lastModifiedAt",
        "lastModifiedBy",
        "translations",
        "availableLanguages",
    ];
    expected.sort();
    assert_eq!(sorted_keys(&post), expected, "{post}");
    assert_eq!(body["result"]["structuredContent"], post);
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {access}"))
                .body(Body::from(list))
                .unwrap(),
        )
        .await
        .unwrap();
    let catalog = json_body(res).await;
    let tool = catalog["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "get_post")
        .unwrap();
    assert_eq!(
        sorted_keys(&tool["inputSchema"]["properties"]),
        ["id", "includeContent", "includeTranslations", "language"]
    );
    let (_, edit) = call_json(&app, &access, "edit_post", json!({"id": "bad"})).await;
    assert_eq!(result_text(&edit), "VALIDATION: id (uuid) required");
    restore_mutations_flag(previous);
}

/// In-memory `tracing` writer: lets a test read what the server logged.
#[derive(Clone)]
struct LogCapture(Arc<std::sync::Mutex<String>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap()
            .push_str(&String::from_utf8_lossy(buf));
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogCapture {
    type Writer = LogCapture;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// POST one JSON-RPC body with a `User-Agent` and return the status.
async fn post_with_agent(app: &axum::Router, token: &str, body: String) -> StatusCode {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .header("user-agent", "probe-agent/1")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn get_post_logs_metadata_without_content_or_token() {
    // Arrange
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    let _limit = LimitGuard::set(4096);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let small = seed_html_post(&conn, "<p>SECRET-BODY-MARKER</p>").await;
    seed_translation(&conn, small, "de").await;
    let big = seed_html_post(&conn, &"SECRET-BODY-MARKER ".repeat(500)).await;
    let buf = Arc::new(std::sync::Mutex::new(String::new()));
    let subscriber = tracing_subscriber::fmt()
        .with_writer(LogCapture(buf.clone()))
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .finish();
    let _log = tracing::subscriber::set_default(subscriber);
    tracing::callsite::rebuild_interest_cache();
    // Act
    assert_eq!(
        post_with_agent(&app, &access, init_body_named("probe", "1")).await,
        StatusCode::OK
    );
    for args in [
        json!({"id": small}),
        json!({"id": uuid::Uuid::new_v4()}),
        json!({"id": small, "language": "fr"}),
        json!({"id": big}),
    ] {
        let status = post_with_agent(&app, &access, tool_call("get_post", args)).await;
        assert_eq!(status, StatusCode::OK);
    }
    // Assert
    let logs = buf.lock().unwrap().clone();
    for needle in [
        "tool=get_post",
        "outcome=ok",
        "outcome=NOT_FOUND",
        "outcome=LANGUAGE_NOT_FOUND",
        "outcome=RESULT_TOO_LARGE",
        "result_bytes=",
        "user_agent=probe-agent/1",
        "client_name=probe",
    ] {
        assert!(logs.contains(needle), "missing {needle} in logs: {logs}");
    }
    let numeric = logs
        .split("result_bytes=")
        .skip(1)
        .all(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    assert!(numeric, "result_bytes not numeric: {logs}");
    assert!(
        !logs.contains("SECRET-BODY-MARKER"),
        "body leaked into logs"
    );
    assert!(!logs.contains(&access), "token leaked into logs");
    restore_mutations_flag(previous);
}

fn init_body_named(name: &str, version: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": name, "version": version} }
    })
    .to_string()
}

#[tokio::test]
async fn initialize_server_version_carries_build_sha_or_unknown() {
    let _guard = ENV.lock().await;
    let (_m, _conn, app, access) = tool_setup(vec![WRITER]).await;
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {access}"))
                .body(Body::from(init_body()))
                .unwrap(),
        )
        .await
        .unwrap();
    let body = json_body(res).await;
    let version = body["result"]["serverInfo"]["version"].as_str().unwrap();
    let (_, suffix) = version.split_once('+').expect(version);
    assert!(
        suffix == "unknown" || (suffix.len() == 7 && suffix.chars().all(|c| c.is_ascii_hexdigit())),
        "{version}"
    );
}

#[tokio::test]
async fn edit_post_keeps_translations() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    let (_, body) = call_json(&app, &access, "edit_post", json!({"id": id, "title": "x"})).await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    let left = domain_posts::entities::post_translations::Entity::find()
        .count(&conn)
        .await
        .unwrap();
    assert_eq!(left, 1);
    restore_mutations_flag(previous);
}

/// `seed_post` with controlled source HTML (its default "Hello world" has no elements).
async fn seed_html_post(conn: &DatabaseConnection, content: &str) -> uuid::Uuid {
    use domain_posts::entities::posts;
    use sea_orm::{ActiveModelTrait, Set};
    let id = seed_post(conn).await;
    posts::ActiveModel {
        id: Set(id),
        content: Set(content.into()),
        ..Default::default()
    }
    .update(conn)
    .await
    .unwrap();
    id
}

async fn translation_rows(
    conn: &DatabaseConnection,
    post_id: uuid::Uuid,
) -> Vec<domain_posts::entities::post_translations::Model> {
    use domain_posts::entities::post_translations::{Column, Entity};
    use sea_orm::{ColumnTrait, QueryFilter, QueryOrder};
    Entity::find()
        .filter(Column::PostId.eq(post_id))
        .order_by_asc(Column::Id)
        .all(conn)
        .await
        .unwrap()
}

async fn count_translations(conn: &DatabaseConnection) -> u64 {
    domain_posts::entities::post_translations::Entity::find()
        .count(conn)
        .await
        .unwrap()
}

const THREE_PART_SOURCE: &str = "<p>One</p><p>Two</p><h2>H</h2>";

fn save_args(id: uuid::Uuid, language: &str, content: &str) -> Value {
    json!({
        "id": id,
        "language": language,
        "title": "Neuer Titel",
        "previewContent": "Neue Vorschau",
        "content": content,
        "contentFormat": "markdown"
    })
}

#[tokio::test]
async fn save_post_translation_creates_and_is_public() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, THREE_PART_SOURCE).await;
    let (_, source) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    assert_eq!(result_json(&source)["content"], THREE_PART_SOURCE);

    let content = "Eins\n\nZwei\n\n## H";
    let (_, body) = call_json(
        &app,
        &access,
        "save_post_translation",
        save_args(id, "de", content),
    )
    .await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    let saved = result_json(&body);
    assert_eq!(saved["language"], "de");
    assert_eq!(saved["replaced"], false);
    assert!(saved["translationId"].is_string(), "{saved}");

    let (_, got) = call_json(
        &app,
        &access,
        "get_post",
        json!({"id": id, "language": "de"}),
    )
    .await;
    let translation = &result_json(&got)["translation"];
    assert_eq!(translation["title"], "Neuer Titel");
    assert_eq!(translation["previewContent"], "Neue Vorschau");
    assert_eq!(translation["content"], content);

    let public =
        domain_posts::domain::graphql::contribute_post_schema(conn.clone(), None, None, false)
            .unwrap();
    let query = format!(
        r#"{{ postTranslations(filters: {{ postId: {{ eq: "{id}" }}, languageCode: {{ eq: "de" }} }}) {{ nodes {{ title content contentFormat }} }} }}"#
    );
    let response = public.execute(query.as_str()).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(
        data["postTranslations"]["nodes"],
        json!([{"title": "Neuer Titel", "content": content, "contentFormat": "markdown"}])
    );
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn save_post_translation_replaces_existing_language() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "vi").await;
    let seeded_id = translation_rows(&conn, id).await[0].id;

    let (_, body) = call_json(
        &app,
        &access,
        "save_post_translation",
        save_args(id, "VI", "Xin chao"),
    )
    .await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    let saved = result_json(&body);
    assert_eq!(saved["replaced"], true);
    assert_eq!(saved["translationId"], seeded_id.to_string());

    let rows = translation_rows(&conn, id).await;
    let vi: Vec<_> = rows
        .iter()
        .filter(|r| r.language_code.to_lowercase() == "vi")
        .collect();
    assert_eq!(vi.len(), 1);
    assert_eq!(vi[0].id, seeded_id);
    assert_eq!(vi[0].language_code, "vi");
    assert_eq!(vi[0].content, "Xin chao");
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn save_post_translation_case_duplicates_updates_first_by_id() {
    use domain_posts::entities::post_translations;
    use sea_orm::{ActiveModelTrait, Set};
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    for (n, lang) in [(1u128, "DE"), (2u128, "de")] {
        post_translations::ActiveModel {
            id: Set(uuid::Uuid::from_u128(n)),
            post_id: Set(id),
            language_code: Set(lang.into()),
            title: Set(format!("{lang} title")),
            slug: Set(format!("{lang}-{id}")),
            preview_content: Set(format!("{lang} preview")),
            content: Set(format!("{lang} content")),
            content_format: Set("html".into()),
        }
        .insert(&conn)
        .await
        .unwrap();
    }
    let before = translation_rows(&conn, id).await;

    let (_, body) = call_json(
        &app,
        &access,
        "save_post_translation",
        save_args(id, "de", "Neu"),
    )
    .await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    assert_eq!(
        result_json(&body)["translationId"],
        uuid::Uuid::from_u128(1).to_string()
    );

    let after = translation_rows(&conn, id).await;
    assert_eq!(after[0].language_code, "DE");
    assert_eq!(after[0].content, "Neu");
    assert_eq!(after[1], before[1]);
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn save_post_translation_rejects_low_paragraph_coverage() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, "<p>1</p><p>2</p><p>3</p><p>4</p><p>5</p><p>6</p>").await;
    seed_translation(&conn, id, "de").await;
    let before = translation_rows(&conn, id).await;

    let (_, body) = call_json(
        &app,
        &access,
        "save_post_translation",
        save_args(id, "de", "a\n\nb"),
    )
    .await;
    assert_eq!(body["result"]["isError"], true, "{body}");
    assert!(
        result_text(&body).contains("translated content has 2"),
        "{body}"
    );
    assert_eq!(translation_rows(&conn, id).await, before);
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn save_post_translation_rejects_new_tags_and_handlers() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, THREE_PART_SOURCE).await;
    seed_translation(&conn, id, "de").await;
    let before = translation_rows(&conn, id).await;
    let count_before = count_translations(&conn).await;

    for content in [
        "Eins\n\nZwei\n\n<script>alert(1)</script>",
        "<p onclick=\"alert(1)\">Eins</p>\n\nZwei\n\n## H",
        "Eins\n\nZwei\n\n[x](javascript:alert(1))",
    ] {
        let (_, body) = call_json(
            &app,
            &access,
            "save_post_translation",
            save_args(id, "de", content),
        )
        .await;
        assert_eq!(body["result"]["isError"], true, "{content}: {body}");
        assert!(result_text(&body).contains("translation"), "{body}");
    }
    assert_eq!(count_translations(&conn).await, count_before);
    assert_eq!(translation_rows(&conn, id).await, before);
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn save_post_translation_invalid_args_write_nothing() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    let before = count_translations(&conn).await;
    let valid = save_args(id, "de", "Hallo");
    let with = |field: &str, value: Value| {
        let mut args = valid.clone();
        args[field] = value;
        args
    };
    let without = |field: &str| {
        let mut args = valid.clone();
        args.as_object_mut().unwrap().remove(field);
        args
    };
    let cases = [
        ("empty title", with("title", json!("")), "DOMAIN"),
        (
            "whitespace content",
            with("content", json!("  \n ")),
            "DOMAIN",
        ),
        ("missing title", without("title"), "VALIDATION"),
        ("missing content", without("content"), "VALIDATION"),
        ("language x", with("language", json!("x")), "VALIDATION"),
        (
            "language de_DE",
            with("language", json!("de_DE")),
            "VALIDATION",
        ),
        ("non-uuid id", with("id", json!("not-a-uuid")), "VALIDATION"),
        (
            "unknown post",
            with("id", json!(uuid::Uuid::new_v4())),
            "DOMAIN",
        ),
    ];
    for (case, args, code) in cases {
        let (_, body) = call_json(&app, &access, "save_post_translation", args).await;
        assert_eq!(body["result"]["isError"], true, "{case}: {body}");
        assert!(result_text(&body).starts_with(code), "{case}: {body}");
        assert_eq!(count_translations(&conn).await, before, "{case}");
    }
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn save_post_translation_fail_closed_when_flag_unset_or_false() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(None);
    for flag in [None, Some("false")] {
        set_mutations_flag(flag);
        let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
        let id = seed_post(&conn).await;
        seed_translation(&conn, id, "de").await;
        let before = translation_rows(&conn, id).await;
        let (_, body) = call_json(
            &app,
            &access,
            "save_post_translation",
            save_args(id, "de", "Hallo"),
        )
        .await;
        assert_eq!(body["result"]["isError"], true, "{flag:?}: {body}");
        assert!(
            result_text(&body).starts_with("MUTATIONS_FAIL_CLOSED"),
            "{flag:?}: {body}"
        );
        assert_eq!(translation_rows(&conn, id).await, before);
        let (_, got) = call_json(&app, &access, "get_post", json!({"id": id})).await;
        assert_eq!(got["result"]["isError"], false, "{got}");
    }
    restore_mutations_flag(previous);
}

#[tokio::test]
async fn save_post_translation_denied_without_writer_role() {
    let _guard = ENV.lock().await;
    let previous = set_mutations_flag(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec!["authenticated"]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    let before = translation_rows(&conn, id).await;
    let res = oneshot_tool(
        &app,
        &access,
        "save_post_translation",
        save_args(id, "de", "Hallo"),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(translation_rows(&conn, id).await, before);
    restore_mutations_flag(previous);
}

// ---- get_post / edit_post contract for AI harnesses ----

async fn post_row(
    conn: &DatabaseConnection,
    id: uuid::Uuid,
) -> domain_posts::entities::posts::Model {
    domain_posts::entities::posts::Entity::find_by_id(id)
        .one(conn)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn get_post_returns_full_post_fields() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    let category_id = post_row(&conn, id).await.category_id;
    seed_translation(&conn, id, "de").await;
    let (_, edited) = call_json(
        &app,
        &access,
        "edit_post",
        json!({"id": id, "tagNames": ["alpha"]}),
    )
    .await;
    assert_eq!(edited["result"]["isError"], false, "{edited}");
    let (_, body) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    let post = result_json(&body);
    assert!(!post["content"].as_str().unwrap().is_empty());
    assert!(!post["previewContent"].as_str().unwrap().is_empty());
    assert_eq!(post["tagNames"], json!(["alpha"]));
    assert_eq!(post["categoryId"], json!(category_id));
    assert!(post["published"].is_boolean());
    assert!(post["rowVersion"].is_i64());
    assert_eq!(post["translations"].as_array().unwrap().len(), 1);
    assert_eq!(post["availableLanguages"], json!(["de"]));
}

#[tokio::test]
async fn edit_post_content_round_trips_through_get_post() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    let (_, before) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    let before = result_json(&before);
    let (_, edited) = call_json(
        &app,
        &access,
        "edit_post",
        json!({"id": id, "content": "Revised **body**", "contentFormat": "markdown", "rowVersion": before["rowVersion"]}),
    )
    .await;
    assert_eq!(edited["result"]["isError"], false, "{edited}");
    let (_, after) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    let after = result_json(&after);
    assert_eq!(after["content"], "Revised **body**");
    assert_eq!(after["contentFormat"], "markdown");
    assert_eq!(
        after["rowVersion"].as_i64().unwrap(),
        before["rowVersion"].as_i64().unwrap() + 1
    );
    assert_eq!(after["title"], before["title"]);
    assert_eq!(after["tagNames"], before["tagNames"]);
    assert_eq!(after["categoryId"], before["categoryId"]);
    assert_eq!(after["translations"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn edit_post_current_row_version_succeeds_and_stale_is_rejected() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    let (_, current) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    let row_version = result_json(&current)["rowVersion"].clone();
    let (_, first) = call_json(
        &app,
        &access,
        "edit_post",
        json!({"id": id, "content": "A", "contentFormat": "markdown", "rowVersion": row_version}),
    )
    .await;
    assert_eq!(first["result"]["isError"], false, "{first}");
    let (_, stale) = call_json(
        &app,
        &access,
        "edit_post",
        json!({"id": id, "content": "B", "rowVersion": row_version}),
    )
    .await;
    assert_eq!(stale["result"]["isError"], true, "{stale}");
    assert!(
        result_text(&stale).contains("Row version is not matched"),
        "{stale}"
    );
    let (_, after) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    assert_eq!(result_json(&after)["content"], "A");
}

#[tokio::test]
async fn edit_post_fail_closed_when_flag_unset_or_false() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    for flag in [None, Some("false")] {
        set_mutations_flag(flag);
        let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
        let id = seed_post(&conn).await;
        let before = post_row(&conn, id).await;
        let (_, body) = call_json(
            &app,
            &access,
            "edit_post",
            json!({"id": id, "content": "changed"}),
        )
        .await;
        assert_eq!(body["result"]["isError"], true, "{flag:?}: {body}");
        assert!(
            result_text(&body).starts_with("MUTATIONS_FAIL_CLOSED"),
            "{flag:?}: {body}"
        );
        let after = post_row(&conn, id).await;
        assert_eq!(after.content, before.content);
        assert_eq!(after.row_version, before.row_version);
    }
}

#[tokio::test]
async fn edit_post_denied_without_writer_role() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec!["authenticated"]).await;
    let id = seed_post(&conn).await;
    let before = post_row(&conn, id).await;
    let res = oneshot_tool(
        &app,
        &access,
        "edit_post",
        json!({"id": id, "content": "changed"}),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(post_row(&conn, id).await, before);
}

#[tokio::test]
async fn edit_post_rejects_translations_argument() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    seed_translation(&conn, id, "vi").await;
    let before = post_row(&conn, id).await;
    let (_, body) = call_json(
        &app,
        &access,
        "edit_post",
        json!({"id": id, "translations": []}),
    )
    .await;
    assert_eq!(body["result"]["isError"], true, "{body}");
    assert!(result_text(&body).starts_with("VALIDATION"), "{body}");
    assert_eq!(count_translations(&conn).await, 2);
    assert_eq!(post_row(&conn, id).await, before);
}

#[tokio::test]
async fn edit_post_ignores_unadvertised_fields() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    let (_, got) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    let mut args = result_json(&got);
    let before = post_row(&conn, id).await;
    let slug = args["slug"].clone();
    let args_obj = args.as_object_mut().unwrap();
    args_obj.remove("translations");
    args_obj.insert("content".into(), json!("echoed and changed"));
    args_obj.insert("contentFormat".into(), json!("markdown"));
    args_obj.insert("createdBy".into(), json!("attacker"));
    args_obj.insert("slug".into(), json!("attacker-slug"));
    let (_, body) = call_json(&app, &access, "edit_post", args).await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    let after = post_row(&conn, id).await;
    assert_eq!(after.content, "echoed and changed");
    assert_eq!(after.created_by, before.created_by);
    assert_eq!(after.title, before.title);
    // The domain modify path derives the slug from the title ("Hello" -> "hello"); the seed
    // uses a unique `hello-<id>` slug, so compare with the title-derived value, not the seed.
    assert_eq!(after.slug, "hello");
    assert_ne!(after.slug, "attacker-slug");
    assert_eq!(slug, json!(before.slug));
    assert_eq!(count_translations(&conn).await, 1);
}

#[test]
fn tools_catalog_has_annotations() {
    let tools = domain_mcp::handlers::tools::catalog();
    for t in &tools {
        let name = t["name"].as_str().unwrap();
        let hint = &t["annotations"]["readOnlyHint"];
        assert!(hint.is_boolean(), "{name}: readOnlyHint missing: {t}");
        let expected = ["list_posts", "get_post", "list_categories"].contains(&name);
        assert_eq!(hint.as_bool().unwrap(), expected, "{name}");
    }
    let edit = tools.iter().find(|t| t["name"] == "edit_post").unwrap();
    assert_eq!(edit["annotations"]["destructiveHint"], true);
    let description = edit["description"].as_str().unwrap();
    assert!(description.contains("rowVersion"));
    assert!(description.contains("save_post_translation"));
}

// ---- get_post structured output ----

fn get_post_output_schema() -> Value {
    domain_mcp::handlers::tools::catalog()
        .into_iter()
        .find(|t| t["name"] == "get_post")
        .unwrap()["outputSchema"]
        .take()
}

/// The schema with `additionalProperties: false` on every object that has `properties`, so
/// that a returned field the published schema does not declare fails the test.
fn strict_copy(schema: &Value) -> Value {
    match schema {
        Value::Object(members) => {
            let mut strict: serde_json::Map<String, Value> = members
                .iter()
                .map(|(key, member)| (key.clone(), strict_copy(member)))
                .collect();
            if members.get("properties").is_some_and(Value::is_object) {
                strict.insert("additionalProperties".into(), json!(false));
            }
            Value::Object(strict)
        }
        Value::Array(items) => items.iter().map(strict_copy).collect(),
        other => other.clone(),
    }
}

/// A post with every optional column set, one edited and one never-edited tag, and `de` and
/// `vi` translations.
async fn seed_full_post(conn: &DatabaseConnection) -> uuid::Uuid {
    use domain_posts::entities::{post_tags, posts, tags};
    use sea_orm::{ActiveModelTrait, Set};
    let id = seed_post(conn).await;
    let now: chrono::DateTime<chrono::FixedOffset> = chrono::Utc::now().into();
    posts::ActiveModel {
        id: Set(id),
        thumbnail_paths: Set(vec!["thumbs/one.png".into(), "thumbs/two.png".into()]),
        last_modified_by: Set(Some("editor".into())),
        last_modified_at: Set(Some(now)),
        ..Default::default()
    }
    .update(conn)
    .await
    .unwrap();
    for (label, edited_by) in [("edited", Some("editor")), ("untouched", None)] {
        let tag_id = uuid::Uuid::new_v4();
        tags::ActiveModel {
            id: Set(tag_id),
            name: Set(format!("{label} {tag_id}")),
            slug: Set(format!("{label}-{tag_id}")),
            created_by: Set("test".into()),
            created_at: Set(now),
            last_modified_by: Set(edited_by.map(Into::into)),
            last_modified_at: Set(edited_by.map(|_| now)),
        }
        .insert(conn)
        .await
        .unwrap();
        post_tags::ActiveModel {
            post_id: Set(id),
            tag_id: Set(tag_id),
        }
        .insert(conn)
        .await
        .unwrap();
    }
    for lang in ["de", "vi"] {
        seed_translation(conn, id, lang).await;
    }
    id
}

/// A post with nothing optional: null preview, never edited, no tags and no translations.
async fn seed_bare_post(conn: &DatabaseConnection) -> uuid::Uuid {
    use domain_posts::entities::posts;
    use sea_orm::{ActiveModelTrait, Set};
    let id = seed_post(conn).await;
    posts::ActiveModel {
        id: Set(id),
        preview_content: Set(None),
        ..Default::default()
    }
    .update(conn)
    .await
    .unwrap();
    id
}

/// The call with only `id`, then every flag combination for each entry of `languages`
/// (`None` leaves the argument out).
fn get_post_argument_sets(id: uuid::Uuid, languages: &[Option<&str>]) -> Vec<Value> {
    let mut sets = vec![json!({"id": id})];
    for language in languages {
        for include_content in [true, false] {
            for include_translations in [true, false] {
                let mut args = json!({
                    "id": id,
                    "includeContent": include_content,
                    "includeTranslations": include_translations
                });
                if let Some(language) = language {
                    args["language"] = json!(language);
                }
                sets.push(args);
            }
        }
    }
    sets
}

#[test]
fn tools_catalog_only_get_post_has_output_schema() {
    let tools = domain_mcp::handlers::tools::catalog();
    let with_schema: Vec<&str> = tools
        .iter()
        .filter(|t| t.get("outputSchema").is_some())
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(with_schema, ["get_post"]);
    let schema = get_post_output_schema();
    assert!(jsonschema::meta::is_valid(&schema), "{schema}");
    assert_eq!(schema["type"], "object");
}

#[tokio::test]
async fn get_post_structured_content_matches_schema_and_text() {
    // Arrange
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let full = seed_full_post(&conn).await;
    let bare = seed_bare_post(&conn).await;
    let schema = get_post_output_schema();
    let published = jsonschema::validator_for(&schema).unwrap();
    let strict = jsonschema::validator_for(&strict_copy(&schema)).unwrap();
    let mut calls = get_post_argument_sets(full, &[None, Some("de")]);
    calls.extend(get_post_argument_sets(bare, &[None]));
    assert_eq!(calls.len(), 9 + 5);
    for args in calls {
        // Act
        let (_, body) = call_json(&app, &access, "get_post", args.clone()).await;
        // Assert
        assert_eq!(body["result"]["isError"], false, "{args}: {body}");
        let structured = &body["result"]["structuredContent"];
        for validator in [&published, &strict] {
            let errors: Vec<String> = validator
                .iter_errors(structured)
                .map(|e| format!("{}: {e}", e.instance_path()))
                .collect();
            assert!(errors.is_empty(), "{args}: {errors:?}");
        }
        assert_eq!(structured, &result_json(&body), "{args}");
    }
    let (_, body) = call_json(&app, &access, "get_post", json!({"id": full})).await;
    let mut undeclared_at_root = body["result"]["structuredContent"].clone();
    let mut undeclared_in_translation = undeclared_at_root.clone();
    undeclared_at_root["undeclared"] = json!(1);
    undeclared_in_translation["translations"][0]["undeclared"] = json!(1);
    assert!(!strict.is_valid(&undeclared_at_root));
    assert!(!strict.is_valid(&undeclared_in_translation));
}

/// The article as a client gets it from each form of one `get_post` response.
fn both_forms(body: &Value) -> [(&'static str, Value); 2] {
    [
        ("text", result_json(body)),
        ("structured", body["result"]["structuredContent"].clone()),
    ]
}

#[tokio::test]
async fn get_post_large_html_is_exact_in_both_forms() {
    // Arrange
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let (id, source, translations) = seed_large_post(&conn, LARGE_BODY_BYTES).await;
    // Act
    let (_, body) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    // Assert: `assert!`, so that a failure does not print megabytes.
    for (form, post) in both_forms(&body) {
        assert!(post["content"] == source.as_str(), "{form}: source");
        let got = post["translations"].as_array().unwrap();
        assert_eq!(got.len(), translations.len(), "{form}");
        for (lang, expected) in &translations {
            let t = got.iter().find(|t| t["languageCode"] == *lang).unwrap();
            assert!(t["content"] == expected.as_str(), "{form}: {lang}");
        }
    }
}

/// Looks like an MCP result, and holds quotes, backslashes, escapes, Unicode and an emoji.
const JSON_LIKE_BODY: &str = r#"{"content":[{"type":"text","text":"{}"}]} "quoted" C:\temp\new \" \\ \u0000 \n Xin chào thế giới 日本語 🚀 </script>"#;

#[tokio::test]
async fn get_post_json_like_unicode_body_is_exact_in_both_forms() {
    // Arrange
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, JSON_LIKE_BODY).await;
    let translated = format!("de {JSON_LIKE_BODY}");
    seed_translation(&conn, id, "de").await;
    set_translation_content(&conn, id, "de", translated.clone()).await;
    // Act
    let (_, body) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    // Assert
    for (form, post) in both_forms(&body) {
        assert_eq!(post["content"], JSON_LIKE_BODY, "{form}");
        assert_eq!(post["translations"][0]["content"], translated, "{form}");
    }
}

/// A second router on the same database whose text limit is `bytes`. The limit is read when
/// the router is built, so the variable is restored before this returns.
async fn app_with_limit(conn: &DatabaseConnection, bytes: usize) -> axum::Router {
    let _limit = LimitGuard::set(bytes);
    app(conn.clone()).await
}

#[tokio::test]
async fn get_post_limit_counts_the_text_once() {
    // Arrange: the body is far longer than the error text, so the error itself fits the limit.
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, &"BODYMARK ".repeat(200)).await;
    let (_, unlimited) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    let text_len = result_text(&unlimited).len();
    let exact = app_with_limit(&conn, text_len).await;
    let one_less = app_with_limit(&conn, text_len - 1).await;
    // Act
    let (_, fits) = call_json(&exact, &access, "get_post", json!({"id": id})).await;
    let (_, refused) = call_json(&one_less, &access, "get_post", json!({"id": id})).await;
    // Assert
    assert_eq!(fits["result"]["isError"], false, "{fits}");
    assert_eq!(fits["result"], unlimited["result"]);
    assert!(fits["result"]["structuredContent"].is_object(), "{fits}");
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert!(
        result_text(&refused).starts_with("RESULT_TOO_LARGE: get_post result is "),
        "{refused}"
    );
    assert!(!refused.to_string().contains("BODYMARK"), "{refused}");
}

#[tokio::test]
async fn get_post_errors_have_no_structured_content() {
    // Arrange
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, &"BODYMARK ".repeat(200)).await;
    let limited = app_with_limit(&conn, 1024).await;
    let cases = [
        (&app, json!({"id": "not-a-uuid"}), "VALIDATION: "),
        (&app, json!({"id": uuid::Uuid::new_v4()}), "NOT_FOUND: "),
        (
            &app,
            json!({"id": id, "language": "fr"}),
            "LANGUAGE_NOT_FOUND: ",
        ),
        (&limited, json!({"id": id}), "RESULT_TOO_LARGE: "),
    ];
    for (router, args, code) in cases {
        // Act
        let (_, body) = call_json(router, &access, "get_post", args).await;
        // Assert
        assert_eq!(body["result"]["isError"], true, "{code}{body}");
        assert!(result_text(&body).starts_with(code), "{code}{body}");
        assert!(
            body["result"].get("structuredContent").is_none(),
            "{code}{body}"
        );
    }
}

#[tokio::test]
async fn list_posts_returns_text_summaries_only() {
    // Arrange
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, "<p>BODYMARK</p>").await;
    // Act
    let (_, body) = call_json(&app, &access, "list_posts", json!({})).await;
    // Assert
    assert_eq!(sorted_keys(&body["result"]), ["content", "isError"]);
    assert_eq!(body["result"]["isError"], false, "{body}");
    let page = result_json(&body);
    assert_eq!(sorted_keys(&page), ["limit", "offset", "posts", "total"]);
    assert_eq!(page["posts"].as_array().unwrap().len(), 1);
    let summary = &page["posts"][0];
    assert_eq!(summary["id"], json!(id));
    assert_eq!(
        sorted_keys(summary),
        [
            "categoryId",
            "createdAt",
            "id",
            "lastModifiedAt",
            "published",
            "rowVersion",
            "slug",
            "tagNames",
            "title"
        ]
    );
    assert!(!body.to_string().contains("BODYMARK"), "{body}");
}

// ---- protocol version ----

/// POST one JSON-RPC request with extra headers and return the parsed response.
async fn rpc_json(
    app: &axum::Router,
    token: &str,
    request: String,
    extra_headers: &[(&str, &str)],
) -> Value {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"));
    for (name, value) in extra_headers {
        builder = builder.header(*name, *value);
    }
    let res = app
        .clone()
        .oneshot(builder.body(Body::from(request)).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    json_body(res).await
}

fn init_request(params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params}).to_string()
}

#[tokio::test]
async fn initialize_negotiates_protocol_version() {
    // Arrange
    let _guard = ENV.lock().await;
    let (_m, _conn, app, access) = tool_setup(vec![WRITER]).await;
    let cases = [
        (json!({"protocolVersion": "2025-03-26"}), "2025-03-26"),
        (json!({"protocolVersion": "2025-06-18"}), "2025-06-18"),
        (json!({"protocolVersion": "2025-11-25"}), "2025-06-18"),
        (json!({"protocolVersion": "2026-07-28"}), "2025-06-18"),
        (json!({"protocolVersion": "2024-11-05"}), "2025-06-18"),
        (json!({}), "2025-06-18"),
        (json!({"protocolVersion": 20250326}), "2025-06-18"),
    ];
    for (params, expected) in cases {
        // Act
        let body = rpc_json(&app, &access, init_request(params.clone()), &[]).await;
        // Assert
        assert_eq!(body["result"]["protocolVersion"], expected, "{params}");
    }
}

#[tokio::test]
async fn initialize_logs_requested_protocol_version() {
    // Arrange
    let _guard = ENV.lock().await;
    let (_m, _conn, app, access) = tool_setup(vec![WRITER]).await;
    let requested = format!("2025-06-18\nFORGED{}", "x".repeat(100));
    let logged = format!("2025-06-18?FORGED{}", "x".repeat(64 - 17));
    let buf = Arc::new(std::sync::Mutex::new(String::new()));
    let subscriber = tracing_subscriber::fmt()
        .with_writer(LogCapture(buf.clone()))
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .finish();
    let _log = tracing::subscriber::set_default(subscriber);
    tracing::callsite::rebuild_interest_cache();
    // Act
    let request = init_request(json!({"protocolVersion": requested}));
    rpc_json(&app, &access, request, &[]).await;
    // Assert
    let logs = buf.lock().unwrap().clone();
    let line = logs.lines().find(|l| l.contains("mcp client")).unwrap();
    assert!(
        line.contains(&format!("protocol_version={logged}")),
        "{line}"
    );
    assert!(!line.contains(&format!("{logged}x")), "not cut: {line}");
    assert!(!logs.contains(&access), "token leaked into logs");
}

#[tokio::test]
async fn get_post_ignores_protocol_version_header() {
    // Arrange
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    let request = tool_call("get_post", json!({"id": id}));
    // Act
    let without = rpc_json(&app, &access, request.clone(), &[]).await;
    // Assert
    assert_eq!(without["result"]["isError"], false, "{without}");
    for version in ["2025-06-18", "2026-07-28"] {
        let headers = [("mcp-protocol-version", version)];
        let with = rpc_json(&app, &access, request.clone(), &headers).await;
        assert_eq!(with, without, "{version}");
    }
}

// ---- client-style parsing of real responses ----

#[tokio::test]
async fn client_parser_reads_get_post_from_both_paths() {
    // Arrange: the body holds a nested `content`, which a parser could mistake for the result.
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, JSON_LIKE_BODY).await;
    let (_, response) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    let mut text_only = response.clone();
    let result = text_only["result"].as_object_mut().unwrap();
    assert!(result.remove("structuredContent").is_some());
    // Act
    let from_structured = client_parser::read_tool_result(&response).unwrap();
    let from_text = client_parser::read_tool_result(&text_only).unwrap();
    // Assert
    assert_eq!(from_structured, from_text);
    assert_eq!(from_structured["id"], json!(id));
    assert_eq!(from_structured["content"], JSON_LIKE_BODY);
}

#[tokio::test]
async fn client_parser_reads_list_posts_from_text() {
    // Arrange
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    // Act
    let (_, response) = call_json(&app, &access, "list_posts", json!({})).await;
    let page = client_parser::read_tool_result(&response).unwrap();
    // Assert
    assert_eq!(page["total"], 1);
    assert_eq!(page["posts"][0]["id"], json!(id));
}

#[tokio::test]
async fn client_parser_keeps_error_codes() {
    // Arrange
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    let cases = [
        (json!({"id": "not-a-uuid"}), "VALIDATION"),
        (json!({"id": uuid::Uuid::new_v4()}), "NOT_FOUND"),
        (json!({"id": id, "language": "fr"}), "LANGUAGE_NOT_FOUND"),
    ];
    for (args, expected) in cases {
        // Act
        let (_, response) = call_json(&app, &access, "get_post", args).await;
        // Assert
        match client_parser::read_tool_result(&response) {
            Err(client_parser::ClientError::Tool { code, message }) => {
                assert_eq!(code, expected);
                assert!(!message.is_empty(), "{expected}");
            }
            other => panic!("{expected}: {other:?}"),
        }
    }
}

// ---- Content format ----

/// Every place `get_post` can show a body also shows its format, with or without the body.
/// The schema test above validates the same results against `outputSchema`.
#[tokio::test]
async fn get_post_returns_the_format_of_every_body() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(None);
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    set_format(&conn, "posts", id, "markdown").await;
    let validator = jsonschema::validator_for(&strict_copy(&get_post_output_schema())).unwrap();
    for include_content in [true, false] {
        let args = json!({"id": id, "includeContent": include_content});
        let (_, body) = call_json(&app, &access, "get_post", args).await;
        let post = result_json(&body);
        assert!(validator.is_valid(&post), "{post}");
        assert_eq!(post["contentFormat"], "markdown");
        assert_eq!(post["translations"][0]["contentFormat"], "html");
        let args = json!({"id": id, "includeContent": include_content, "language": "de"});
        let (_, body) = call_json(&app, &access, "get_post", args).await;
        let post = result_json(&body);
        assert!(validator.is_valid(&post), "{post}");
        assert_eq!(post["translation"]["contentFormat"], "html");
    }
    let schema = get_post_output_schema();
    let required = |s: &Value| {
        s["required"]
            .as_array()
            .unwrap()
            .contains(&json!("contentFormat"))
    };
    assert!(required(&schema));
    assert!(required(&schema["properties"]["translation"]));
    assert!(required(&schema["properties"]["translations"]["items"]));
}

/// Changes only the stored format of one row of `table`.
async fn set_format(conn: &DatabaseConnection, table: &str, id: uuid::Uuid, format: &str) {
    use sea_orm::ConnectionTrait;
    conn.execute_unprepared(&format!(
        "UPDATE {table} SET content_format = '{format}' WHERE id = '{id}'"
    ))
    .await
    .unwrap();
}

const FORMAT_REFUSAL: &str =
    "New or changed content must be Markdown. Send contentFormat \"markdown\".";

/// `(content, content_format, original_html)` of one row of `table`, read with SQL because no
/// entity or API exposes the backup.
async fn stored_body(
    conn: &DatabaseConnection,
    table: &str,
    id: uuid::Uuid,
) -> (String, String, Option<String>) {
    use sea_orm::{ConnectionTrait, DbBackend, Statement};
    let row = conn
        .query_one(Statement::from_string(
            DbBackend::Postgres,
            format!("SELECT content, content_format, original_html FROM {table} WHERE id = '{id}'"),
        ))
        .await
        .unwrap()
        .unwrap();
    (
        row.try_get("", "content").unwrap(),
        row.try_get("", "content_format").unwrap(),
        row.try_get("", "original_html").unwrap(),
    )
}

#[tokio::test]
async fn create_and_edit_post_refuse_undeclared_or_html_content() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    let before = post_row(&conn, id).await;
    let posts = count_posts(&conn).await;
    for format in [None, Some("html")] {
        let mut create =
            json!({"title": "New", "content": "<p>x</p>", "categoryId": before.category_id});
        let mut edit = json!({"id": id, "content": "<p>x</p>"});
        if let Some(format) = format {
            create["contentFormat"] = json!(format);
            edit["contentFormat"] = json!(format);
        }
        for (tool, args) in [("create_post", create), ("edit_post", edit)] {
            let (_, body) = call_json(&app, &access, tool, args).await;
            assert_eq!(body["result"]["isError"], true, "{tool} {format:?}: {body}");
            assert!(result_text(&body).contains(FORMAT_REFUSAL), "{body}");
        }
    }
    let (_, body) = call_json(
        &app,
        &access,
        "edit_post",
        json!({"id": id, "title": "x", "contentFormat": "markdown"}),
    )
    .await;
    assert!(
        result_text(&body).starts_with("VALIDATION: contentFormat"),
        "{body}"
    );
    assert_eq!(count_posts(&conn).await, posts);
    assert_eq!(post_row(&conn, id).await, before);
}

#[tokio::test]
async fn tools_that_send_no_content_never_convert_a_body() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let html = "<p>One</p>\r\n<p>`$`</p>  ";
    let id = seed_html_post(&conn, html).await;
    seed_translation(&conn, id, "de").await;
    let translation_id = translation_rows(&conn, id).await[0].id;
    let translation = stored_body(&conn, "post_translations", translation_id).await;
    for (tool, args) in [
        ("edit_post", json!({"id": id, "title": "Other title"})),
        ("publish_post", json!({"id": id})),
        (
            "assign_tags_to_post",
            json!({"id": id, "tagNames": ["alpha"]}),
        ),
    ] {
        let (_, body) = call_json(&app, &access, tool, args).await;
        assert_eq!(body["result"]["isError"], false, "{tool}: {body}");
        assert_eq!(
            stored_body(&conn, "posts", id).await,
            (html.to_string(), "html".to_string(), None),
            "{tool}"
        );
        assert_eq!(
            stored_body(&conn, "post_translations", translation_id).await,
            translation,
            "{tool}"
        );
    }
    let saved = post_row(&conn, id).await;
    assert!(saved.published);
    assert_eq!(saved.title, "Other title");
}

#[tokio::test]
async fn edit_post_backs_up_the_html_once_and_never_returns_it() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let html = "<p>ORIGINAL-HTML</p>\r\n";
    let id = seed_html_post(&conn, html).await;
    for content in ["# First", "# Second"] {
        let (_, body) = call_json(
            &app,
            &access,
            "edit_post",
            json!({"id": id, "content": content, "contentFormat": "markdown"}),
        )
        .await;
        assert_eq!(body["result"]["isError"], false, "{body}");
        assert_eq!(
            stored_body(&conn, "posts", id).await,
            (content.into(), "markdown".into(), Some(html.into()))
        );
    }
    let (_, body) = call_json(&app, &access, "get_post", json!({"id": id})).await;
    assert_eq!(result_json(&body)["contentFormat"], "markdown");
    assert!(!body.to_string().contains("ORIGINAL-HTML"), "{body}");
    assert!(!body.to_string().contains("originalHtml"), "{body}");
}

#[test]
fn write_tool_schemas_declare_the_content_format() {
    let tools = domain_mcp::handlers::tools::catalog();
    let find = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap();
    for name in ["create_post", "edit_post", "save_post_translation"] {
        let input = &find(name)["inputSchema"];
        assert_eq!(
            input["properties"]["contentFormat"]["enum"],
            json!(["markdown"]),
            "{name}"
        );
        assert!(find(name)["description"]
            .as_str()
            .unwrap()
            .contains("Markdown"));
    }
    for name in ["create_post", "save_post_translation"] {
        let required = &find(name)["inputSchema"]["required"];
        assert!(required
            .as_array()
            .unwrap()
            .contains(&json!("contentFormat")));
    }
}

#[tokio::test]
async fn save_post_translation_refuses_html_and_undeclared_content() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_html_post(&conn, THREE_PART_SOURCE).await;
    seed_translation(&conn, id, "de").await;
    let before = translation_rows(&conn, id).await;
    // A replaced language and a new one.
    for language in ["de", "fr"] {
        for format in [Value::Null, json!("html")] {
            let mut args = save_args(id, language, "<p>Eins</p><p>Zwei</p><h2>H</h2>");
            args["contentFormat"] = format;
            let (_, body) = call_json(&app, &access, "save_post_translation", args).await;
            assert_eq!(body["result"]["isError"], true, "{body}");
            assert!(result_text(&body).contains(FORMAT_REFUSAL), "{body}");
        }
    }
    assert_eq!(translation_rows(&conn, id).await, before);
}

/// The same checks for a source that is still HTML and for a Markdown one.
#[tokio::test]
async fn save_post_translation_checks_both_source_formats() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let html = "<h2>H</h2><p>One</p><p>Two <u>x</u></p><ul><li>a</li><li>b</li></ul>\
                <pre><code>&lt;script&gt;</code></pre>";
    let markdown = "## H\n\nOne\n\nTwo <u>x</u>\n\n- a\n- b\n\n```\n<script>\n```";
    let faithful =
        "## H\n\nEins\n\nZwei <u>x</u>\n\n- a\n- b\n\n```\n<script>alert(1)</script>\n```";
    for (source, format) in [(html, "html"), (markdown, "markdown")] {
        let id = seed_html_post(&conn, source).await;
        set_format(&conn, "posts", id, format).await;
        for (content, reason) in [
            ("## H\n\nEins".to_string(), "minimum required is 2"),
            (
                format!("{faithful}\n\n<iframe src=\"https://x\"></iframe>"),
                "iframe",
            ),
            (format!("{faithful}\n\n<u onclick=\"x\">y</u>"), "onclick"),
            (format!("{faithful}\n\n[y](javascript:x)"), "javascript:"),
        ] {
            let args = save_args(id, "de", &content);
            let (_, body) = call_json(&app, &access, "save_post_translation", args).await;
            assert_eq!(
                body["result"]["isError"], true,
                "{format} {content}: {body}"
            );
            assert!(result_text(&body).contains(reason), "{format}: {body}");
            assert!(translation_rows(&conn, id).await.is_empty());
        }
        let args = save_args(id, "de", faithful);
        let (_, body) = call_json(&app, &access, "save_post_translation", args).await;
        assert_eq!(body["result"]["isError"], false, "{format}: {body}");
        let row = &translation_rows(&conn, id).await[0];
        assert_eq!(row.content, faithful);
        assert_eq!(row.content_format, "markdown");
    }
}

#[tokio::test]
async fn save_post_translation_backs_up_the_html_once() {
    let _guard = ENV.lock().await;
    let _flag = FlagGuard::set(Some("true"));
    let (_m, conn, app, access) = tool_setup(vec![WRITER]).await;
    let id = seed_post(&conn).await;
    seed_translation(&conn, id, "de").await;
    let html = "<p>ORIGINAL-HTML</p>\r\n";
    set_translation_content(&conn, id, "de", html.into()).await;
    let translation_id = translation_rows(&conn, id).await[0].id;

    // The stored text sent back unchanged converts nothing, even when only the title changes.
    let mut same = save_args(id, "de", html);
    same["contentFormat"] = json!("html");
    let (_, body) = call_json(&app, &access, "save_post_translation", same).await;
    assert_eq!(body["result"]["isError"], false, "{body}");
    assert_eq!(
        stored_body(&conn, "post_translations", translation_id).await,
        (html.into(), "html".into(), None)
    );
    assert_eq!(translation_rows(&conn, id).await[0].title, "Neuer Titel");

    for content in ["Erste", "Zweite"] {
        let args = save_args(id, "DE", content);
        let (_, body) = call_json(&app, &access, "save_post_translation", args).await;
        assert_eq!(body["result"]["isError"], false, "{body}");
        assert_eq!(
            stored_body(&conn, "post_translations", translation_id).await,
            (content.into(), "markdown".into(), Some(html.into()))
        );
    }
    for args in [json!({"id": id}), json!({"id": id, "language": "de"})] {
        let (_, body) = call_json(&app, &access, "get_post", args).await;
        assert!(!body.to_string().contains("ORIGINAL-HTML"), "{body}");
    }
}
