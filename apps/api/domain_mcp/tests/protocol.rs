//! Streamable HTTP test client: axum `oneshot` JSON-RPC 2025-03-26.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use domain_auth::oauth::migrations as oauth_migrations;
use domain_auth::testing as store;
use domain_auth::oauth_secrets::{generate_secret, oauth_key_from_env};
use domain_auth::DomainAuthService;
use domain_interface::DomainService;
use domain_interface::DomainContext;
use domain_mcp::domain::config::McpConfig;
use domain_mcp::domain::config::hmac_key_from_env;
use domain_mcp::infra::credential_store::issue;
use domain_mcp::migrations;
use domain_mcp::api::mcp::mcp_post;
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
    assert!(!names.iter().any(|n| n.contains("image") || n.contains("generat")));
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

    let published = oneshot_tool(
        &app,
        &access,
        "publish_post",
        json!({"id": post_id}),
    )
    .await;
    assert_eq!(published.status(), StatusCode::OK);
    let published_body = json_body(published).await;
    assert_eq!(published_body["result"]["isError"], false);
    let post = domain_posts::entities::posts::Entity::find_by_id(
        uuid::Uuid::parse_str(&post_id).unwrap(),
    )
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
    let listed = json_body(oneshot_tool(&app, &access, "list_posts", json!({"limit": 5})).await).await;
    assert_eq!(listed["result"]["isError"], false);
    let page: Value = serde_json::from_str(result_text(&listed)).unwrap();
    assert!(page["posts"].as_array().unwrap().iter().any(|p| p["id"] == post_id.as_str()));

    let cats = json_body(oneshot_tool(&app, &access, "list_categories", json!({})).await).await;
    let cats: Value = serde_json::from_str(result_text(&cats)).unwrap();
    assert!(cats.as_array().unwrap().iter().any(|c| c["id"] == category_id.as_str()));

    // Tags assigned by id only; a later partial edit keeps them.
    let assigned = json_body(
        oneshot_tool(&app, &access, "assign_tags_to_post", json!({"id": post_id, "tagNames": ["alpha"]})).await,
    )
    .await;
    assert_eq!(assigned["result"]["isError"], false, "{assigned}");
    let partial = json_body(
        oneshot_tool(&app, &access, "edit_post", json!({"id": post_id, "title": "Partial"})).await,
    )
    .await;
    assert_eq!(partial["result"]["isError"], false, "{partial}");
    let got = json_body(oneshot_tool(&app, &access, "get_post", json!({"id": post_id})).await).await;
    let got: Value = serde_json::from_str(result_text(&got)).unwrap();
    assert_eq!(got["title"], "Partial");
    assert_eq!(got["tagNames"], json!(["alpha"]));
    assert_eq!(got["published"], true);

    let cat_tags = json_body(
        oneshot_tool(&app, &access, "assign_tags_to_category", json!({"id": category_id, "tagNames": ["beta"]})).await,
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
    let res = oneshot_tool(
        &app,
        &access,
        "create_post",
        json!({"title": "revoked"}),
    )
    .await;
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
    let res = oneshot_tool(
        &app,
        &access,
        "create_post",
        json!({"title": "reader"}),
    )
    .await;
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
    let issued = issue(&conn, &hmac_key_from_env().unwrap(), USER, "http://127.0.0.1:8989/mcp")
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
