use std::sync::Arc;

use tokio::sync::Mutex;

static ENV: Mutex<()> = Mutex::const_new(());

use axum::body::Body;
use axum::http::{Request, StatusCode};
use domain_auth::oauth::migrations;
use domain_auth::oauth_secrets::oauth_key_from_env;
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

fn ctx(conn: DatabaseConnection) -> DomainContext {
    DomainContext {
        conn: Arc::new(conn),
        graphql_immutable: schema(),
        graphql_mutable: schema(),
    }
}

fn set_env() {
    std::env::set_var("OAUTH_ISSUER", ISSUER);
    std::env::set_var("OAUTH_SECRET_KEY", OAUTH_KEY);
    std::env::set_var("MCP_CREDENTIAL_HMAC_KEY", LEGACY);
    std::env::set_var("SUPABASE_JWT_SECRET", JWT);
    std::env::set_var("AUTHORIZATION_AUDIENCE", "authenticated");
    std::env::set_var("MCP_RESOURCE_URL", RESOURCE);
    std::env::remove_var("OAUTH_RATE_LIMIT_PER_MINUTE");
}

async fn db() -> DatabaseConnection {
    let space = setup_test_space().await;
    let db = space.postgres.get_database_connection().await;
    migrations::run(&db).await.unwrap();
    std::mem::forget(space);
    db
}

async fn router(conn: DatabaseConnection) -> axum::Router {
    let ctx = ctx(conn);
    let regs = DomainAuthService::new().register_routes(&ctx);
    let mut app = axum::Router::new();
    for r in regs {
        app = app.merge(r.router);
    }
    app.with_state(ctx)
}

async fn json_body(res: axum::response::Response) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(json!({}))
}

fn jwt_for(sub: &str) -> String {
    let claims = json!({
        "sub": sub,
        "email": "w@example.com",
        "aud": "authenticated",
        "role": "authenticated",
        "exp": 4102444800i64,
        "iat": 1700000000i64,
        "app_metadata": { "roles": ["my-headless-cms-writer"] }
    });
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(JWT.as_bytes()),
    )
    .unwrap()
}

async fn mock_roles(writer: bool) -> MockServer {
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

fn s256(verifier: &str) -> String {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

#[tokio::test]
async fn as_and_rs_metadata_match_env() {
    let _g = ENV.lock().await;
    set_env();
    let app = router(db().await).await;
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/oauth-authorization-server")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    assert_eq!(body["issuer"], ISSUER);
    assert!(body["authorization_endpoint"].as_str().unwrap().ends_with("/oauth/authorize"));
    assert!(body["token_endpoint"].as_str().unwrap().ends_with("/oauth/token"));
    assert!(body["registration_endpoint"].as_str().unwrap().ends_with("/oauth/register"));
    assert!(body["revocation_endpoint"].as_str().unwrap().ends_with("/oauth/revoke"));
    let methods = body["code_challenge_methods_supported"].as_array().unwrap();
    assert!(methods.iter().any(|v| v == "S256"));
    let grants = body["grant_types_supported"].as_array().unwrap();
    assert!(grants.iter().any(|v| v == "authorization_code"));
    assert!(grants.iter().any(|v| v == "refresh_token"));

    let res = app
        .oneshot(
            Request::builder()
                .uri("/.well-known/oauth-protected-resource/mcp")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    assert_eq!(body["resource"], RESOURCE);
    assert_eq!(body["authorization_servers"][0], ISSUER);
}

#[tokio::test]
async fn register_is_public_only_and_rate_limited() {
    let _g = ENV.lock().await;
    set_env();
    let app = router(db().await).await;
    let req = || {
        Request::builder()
            .method("POST")
            .uri("/oauth/register")
            .header("content-type", "application/json")
            .header("x-forwarded-for", "203.0.113.9")
            .body(Body::from(
                json!({"redirect_uris":["http://127.0.0.1/cb"],"client_name":"c"}).to_string(),
            ))
            .unwrap()
    };
    let res = app.clone().oneshot(req()).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let body = json_body(res).await;
    assert!(body.get("client_id").is_some());
    assert_eq!(body["token_endpoint_auth_method"], "none");
    assert!(body.get("client_secret").is_none());
    let burst = || {
        Request::builder()
            .method("POST")
            .uri("/oauth/register")
            .header("content-type", "application/json")
            .header("x-forwarded-for", "198.51.100.77")
            .body(Body::from(
                json!({"redirect_uris":["http://127.0.0.1/cb"],"client_name":"c"}).to_string(),
            ))
            .unwrap()
    };
    let mut last = StatusCode::CREATED;
    for _ in 0..40 {
        last = app.clone().oneshot(burst()).await.unwrap().status();
        if last == StatusCode::TOO_MANY_REQUESTS {
            break;
        }
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
}

async fn register_client(app: &axum::Router, redirect: &str) -> String {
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

#[tokio::test]
async fn authorize_unauthenticated_redirects_to_login() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let uri = format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource={RESOURCE}&code_challenge=abc&code_challenge_method=S256"
    );
    let res = app
        .oneshot(Request::builder().uri(&uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);
    let loc = res.headers().get("location").unwrap().to_str().unwrap();
    assert!(loc.starts_with("/admin/login?from="));
}

#[tokio::test]
async fn authorize_rejects_wrong_resource_and_missing_pkce_and_bad_redirect() {
    let _g = ENV.lock().await;
    set_env();
    let app = router(db().await).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource=https://evil.example/mcp&code_challenge=abc&code_challenge_method=S256"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(res.status().is_redirection() || res.status().is_client_error());
    let loc = res
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(loc.contains("invalid_target") || res.status() == StatusCode::BAD_REQUEST);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource={RESOURCE}"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let loc = res
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(loc.contains("invalid_request") || res.status() == StatusCode::BAD_REQUEST);

    let res = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=http://127.0.0.1/other&scope=mcp:read&resource={RESOURCE}&code_challenge=abc&code_challenge_method=S256"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn consent_csrf_and_role_denial() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(false).await;
    let app = router(db().await).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let token = jwt_for(USER);
    let uri = format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource={RESOURCE}&code_challenge=abc&code_challenge_method=S256"
    );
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
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let _writer = mock_roles(true).await;
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/authorize")
                .header("content-type", "application/x-www-form-urlencoded")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(format!(
                    "client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource={RESOURCE}&code_challenge=abc&code_challenge_method=S256&csrf=bad&decision=allow"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn code_exchange_refresh_rotate_and_logs_omit_secrets() {
    let _g = ENV.lock().await;
    set_env();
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
    let _roles = mock_roles(true).await;
    let conn = db().await;
    let app = router(conn).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let verifier = "pkce-verifier-plain-43-chars-minimum-ok";
    let challenge = s256(verifier);
    let token = jwt_for(USER);
    let uri = format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource={RESOURCE}&code_challenge={challenge}&code_challenge_method=S256"
    );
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
    let set_cookie = res
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let csrf = set_cookie
        .split(';')
        .next()
        .unwrap()
        .strip_prefix("oauth_csrf=")
        .unwrap();
    let html = String::from_utf8(
        res.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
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
                    "client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource={RESOURCE}&code_challenge={challenge}&code_challenge_method=S256&csrf={csrf}&decision=allow"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);
    let loc = res.headers().get("location").unwrap().to_str().unwrap().to_string();
    let code = loc
        .split("code=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string();
    assert!(!code.contains('.'));

    let token_body = format!(
        "grant_type=authorization_code&code={code}&redirect_uri=http://127.0.0.1/cb&client_id={client_id}&code_verifier={verifier}&resource={RESOURCE}"
    );
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/token")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(token_body.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    let access = body["access_token"].as_str().unwrap().to_string();
    let refresh = body["refresh_token"].as_str().unwrap().to_string();
    assert_eq!(access.split('.').count(), 1);
    assert!(!access.starts_with("eyJ"));

    let reuse = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/token")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(token_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reuse.status(), StatusCode::BAD_REQUEST);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/token")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "grant_type=refresh_token&refresh_token={refresh}"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    let new_refresh = body["refresh_token"].as_str().unwrap().to_string();
    let new_access = body["access_token"].as_str().unwrap().to_string();

    let old = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/token")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "grant_type=refresh_token&refresh_token={refresh}"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(old.status(), StatusCode::BAD_REQUEST);

    let _ = oauth_key_from_env().unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/revoke")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!("token={new_access}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let _ = new_refresh;
    let logs = log_buf.lock().unwrap().clone();
    assert!(logs.contains("oauth access token issued"));
    assert!(logs.contains(USER));
    assert!(!logs.contains(&access));
    assert!(!logs.contains(&refresh));
    assert!(!logs.contains(&code));
    assert!(!logs.contains(verifier));
}

#[tokio::test]
async fn token_rejects_wrong_resource() {
    let _g = ENV.lock().await;
    set_env();
    let app = router(db().await).await;
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/token")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(
                    "grant_type=authorization_code&code=x&redirect_uri=http://127.0.0.1/cb&client_id=c&code_verifier=v&resource=https://evil.example/mcp",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let body = json_body(res).await;
    assert_eq!(body["error"], "invalid_target");
}

#[tokio::test]
async fn token_and_authorize_bursts_return_429() {
    let _g = ENV.lock().await;
    set_env();
    std::env::set_var("OAUTH_RATE_LIMIT_PER_MINUTE", "5");
    let app = router(db().await).await;
    let mut last = StatusCode::OK;
    for _ in 0..20 {
        last = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/oauth/token")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .header("x-forwarded-for", "198.51.100.88")
                    .body(Body::from("grant_type=authorization_code&code=x&redirect_uri=http://127.0.0.1/cb&client_id=c&code_verifier=v&resource=http://127.0.0.1:8989/mcp"))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status();
        if last == StatusCode::TOO_MANY_REQUESTS {
            break;
        }
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);

    let mut last = StatusCode::OK;
    for _ in 0..20 {
        last = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/oauth/authorize?response_type=code")
                    .header("x-forwarded-for", "198.51.100.89")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status();
        if last == StatusCode::TOO_MANY_REQUESTS {
            break;
        }
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    std::env::remove_var("OAUTH_RATE_LIMIT_PER_MINUTE");
}
