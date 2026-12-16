//! Connected apps (UX P2): `GET /oauth/grants`, `DELETE /oauth/grants/{client_id}`,
//! last-use tracking and admin approval (`/oauth/clients/{client_id}/verified`), with
//! Postgres, wiremock and the `/mcp` resource on the same DB.

use tokio::sync::Mutex;

static ENV: Mutex<()> = Mutex::const_new(());

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use domain_auth::oauth_secrets::{generate_secret, oauth_key_from_env};
use domain_auth::testing as store;
use domain_auth::{DomainAuthService, SupabaseAuthConfig, SupabaseAuthLayer};
use domain_interface::{DomainService, Mount};
use domain_mcp::DomainMcpService;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use serde_json::{json, Value};
use tower::ServiceExt;

const USER_B: &str = "22222222-2222-2222-2222-222222222222";
const WRITER: &str = "my-headless-cms-writer";
const ADMIN: &str = "my-headless-cms-administrator";

fn layer(required_roles: &[&str]) -> SupabaseAuthLayer {
    SupabaseAuthLayer::new(SupabaseAuthConfig {
        supabase_url: "http://127.0.0.1:1".into(),
        jwt_secret: JWT.into(),
        expected_audience: "authenticated".into(),
        required_roles: required_roles.iter().map(|r| r.to_string()).collect(),
    })
}

/// Auth and MCP routes composed by mount like the gateway: Protected routes for writers
/// and administrators, Administrator routes for administrators only (test-minted GoTrue
/// JWTs), `/mcp` public with its own Bearer check.
fn app(conn: DatabaseConnection) -> axum::Router {
    let ctx = ctx(conn);
    let mut public = axum::Router::new();
    let mut protected = axum::Router::new();
    let mut administrator = axum::Router::new();
    let services: [Box<dyn DomainService>; 2] = [
        Box::new(DomainAuthService::new()),
        Box::new(DomainMcpService::new()),
    ];
    for service in services {
        for reg in service.register_routes(&ctx) {
            match reg.mount {
                Mount::Protected => protected = protected.merge(reg.router),
                Mount::Administrator => administrator = administrator.merge(reg.router),
                _ => public = public.merge(reg.router),
            }
        }
    }
    public
        .merge(protected.layer(layer(&[WRITER, ADMIN])))
        .merge(administrator.layer(layer(&[ADMIN])))
        .with_state(ctx)
}

async fn send(app: &axum::Router, req: Request<Body>) -> axum::response::Response {
    app.clone().oneshot(req).await.unwrap()
}

async fn list(app: &axum::Router, sub: &str) -> Vec<Value> {
    let res = send(
        app,
        Request::builder()
            .uri("/oauth/grants")
            .header("authorization", format!("Bearer {}", jwt_for(sub)))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    json_body(res).await.as_array().unwrap().clone()
}

async fn delete(app: &axum::Router, sub: &str, client_id: &str) -> StatusCode {
    send(
        app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/oauth/grants/{client_id}"))
            .header("authorization", format!("Bearer {}", jwt_for(sub)))
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .status()
}

async fn mcp_initialize(app: &axum::Router, access: &str) -> StatusCode {
    send(
        app,
        Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {access}"))
            .body(Body::from(
                json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}).to_string(),
            ))
            .unwrap(),
    )
    .await
    .status()
}

/// A token pair for `client` and `sub`, stored as a code exchange would; `(access, refresh)`.
async fn pair(conn: &DatabaseConnection, client: &str, sub: &str) -> (String, String) {
    let key = oauth_key_from_env().unwrap();
    let (access, refresh) = (generate_secret().unwrap(), generate_secret().unwrap());
    let grant = store::TokenGrant {
        client_id: client,
        sub,
        resource: RESOURCE,
        scope: "mcp:read",
    };
    let hash = store::insert_access(conn, &key, &access, &grant)
        .await
        .unwrap();
    store::insert_refresh(conn, &key, &refresh, hash, &grant)
        .await
        .unwrap();
    (access, refresh)
}

async fn clients(conn: &DatabaseConnection) {
    let uris = ["http://127.0.0.1/cb".to_string()];
    for (id, name) in [
        ("app-x", "X"),
        ("app-y", "Y"),
        ("cms-admin", "My CMS admin"),
    ] {
        store::insert_client(conn, id, name, &uris).await.unwrap();
    }
    conn.execute_unprepared(
        "UPDATE oauth_clients SET first_party = TRUE WHERE client_id = 'cms-admin'",
    )
    .await
    .unwrap();
}

async fn last_used(
    conn: &DatabaseConnection,
    access: &str,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let key = oauth_key_from_env().unwrap();
    let hash = key.hash(domain_auth::OAuthSecretPurpose::AccessToken, access);
    conn.query_one(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT last_used_at FROM oauth_access_tokens WHERE token_hash = $1",
        [hash.to_vec().into()],
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get("", "last_used_at")
    .unwrap()
}

#[tokio::test]
async fn grants_are_own_third_party_only_and_delete_leaks_nothing() {
    let _g = ENV.lock().await;
    set_env();
    let conn = db().await;
    clients(&conn).await;
    let (a_x, _) = pair(&conn, "app-x", USER).await;
    pair(&conn, "cms-admin", USER).await;
    pair(&conn, "app-y", USER_B).await;
    let app = app(conn.clone());

    let a = list(&app, USER).await;
    assert_eq!(a.len(), 1, "{a:?}");
    assert_eq!(a[0]["client_id"], "app-x");
    assert_eq!(a[0]["name"], "X");
    assert_eq!(a[0]["status"], "active");
    for key in ["connected_at", "last_used_at"] {
        assert!(a[0].get(key).is_some(), "{key}");
    }

    assert_eq!(delete(&app, USER_B, "app-x").await, StatusCode::NOT_FOUND);
    assert_eq!(
        mcp_initialize(&app, &a_x).await,
        StatusCode::OK,
        "A's X token still valid"
    );
    assert_eq!(delete(&app, USER, "cms-admin").await, StatusCode::NOT_FOUND);
    assert_eq!(delete(&app, USER, "unknown").await, StatusCode::NOT_FOUND);

    let res = send(
        &app,
        Request::builder()
            .uri("/oauth/grants")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn delete_revokes_access_and_refresh_and_removes_expired_grants() {
    let _g = ENV.lock().await;
    set_env();
    let conn = db().await;
    clients(&conn).await;
    let (access, refresh) = pair(&conn, "app-x", USER).await;
    let app = app(conn.clone());
    assert_eq!(mcp_initialize(&app, &access).await, StatusCode::OK);

    assert_eq!(delete(&app, USER, "app-x").await, StatusCode::NO_CONTENT);
    assert_eq!(
        mcp_initialize(&app, &access).await,
        StatusCode::UNAUTHORIZED
    );
    let res = common::refresh(&app, "app-x", &refresh).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(res).await, json!({"error": "invalid_grant"}));
    assert!(list(&app, USER).await.is_empty());

    pair(&conn, "app-y", USER).await;
    conn.execute_unprepared(
        "UPDATE oauth_refresh_tokens SET expires_at = NOW() - INTERVAL '1 hour' WHERE client_id = 'app-y'",
    )
    .await
    .unwrap();
    let grants = list(&app, USER).await;
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0]["status"], "expired");
    assert_eq!(delete(&app, USER, "app-y").await, StatusCode::NO_CONTENT);
    assert!(list(&app, USER).await.is_empty());
}

#[tokio::test]
async fn last_used_is_written_at_most_once_a_minute() {
    let _g = ENV.lock().await;
    set_env();
    let conn = db().await;
    clients(&conn).await;
    let (access, _) = pair(&conn, "app-x", USER).await;
    let app = app(conn.clone());
    assert_eq!(last_used(&conn, &access).await, None);

    assert_eq!(mcp_initialize(&app, &access).await, StatusCode::OK);
    let first = last_used(&conn, &access)
        .await
        .expect("set by the first call");
    let shown = list(&app, USER).await;
    assert!(shown[0]["last_used_at"].is_string(), "{shown:?}");

    assert_eq!(mcp_initialize(&app, &access).await, StatusCode::OK);
    assert_eq!(
        last_used(&conn, &access).await,
        Some(first),
        "unchanged within 60 s"
    );
}

#[tokio::test]
async fn connected_at_is_the_grant_time_and_survives_rotation() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let conn = db().await;
    let app = app(conn.clone());
    let (client_id, _access, refresh_token) = obtain_pair(&app).await;
    let granted: Option<chrono::DateTime<chrono::Utc>> = conn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT granted_at FROM oauth_refresh_tokens WHERE client_id = $1",
            [client_id.clone().into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "granted_at")
        .unwrap();
    let granted = granted.expect("code exchange writes granted_at");
    let before = list(&app, USER).await;
    let connected: chrono::DateTime<chrono::Utc> =
        serde_json::from_value(before[0]["connected_at"].clone()).unwrap();
    assert_eq!(connected, granted);

    let res = common::refresh(&app, &client_id, &refresh_token).await;
    assert_eq!(res.status(), StatusCode::OK);
    let after = list(&app, USER).await;
    assert_eq!(after.len(), 1);
    assert_eq!(after[0]["connected_at"], before[0]["connected_at"]);
}

#[tokio::test]
async fn me_returns_the_actor_and_needs_a_token() {
    let _g = ENV.lock().await;
    set_env();
    let app = app(db().await);
    let res = send(
        &app,
        Request::builder()
            .uri("/oauth/me")
            .header("authorization", format!("Bearer {}", jwt_for(USER)))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        json_body(res).await,
        json!({"sub": USER, "email": "w@example.com", "roles": ["my-headless-cms-writer"]})
    );
    let res = send(
        &app,
        Request::builder()
            .uri("/oauth/me")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn cms_api_token_is_refused_by_mcp() {
    let _g = ENV.lock().await;
    set_env();
    let conn = db().await;
    let key = oauth_key_from_env().unwrap();
    let access = generate_secret().unwrap();
    let grant = store::TokenGrant {
        client_id: "cms-admin",
        sub: USER,
        resource: ISSUER,
        scope: "cms:api",
    };
    store::insert_access(&conn, &key, &access, &grant)
        .await
        .unwrap();
    let app = app(conn);
    assert_eq!(
        mcp_initialize(&app, &access).await,
        StatusCode::UNAUTHORIZED
    );
}

async fn set_verified(app: &axum::Router, roles: &[&str], client_id: &str, verified: bool) -> StatusCode {
    send(
        app,
        Request::builder()
            .method(if verified { "PUT" } else { "DELETE" })
            .uri(format!("/oauth/clients/{client_id}/verified"))
            .header("authorization", format!("Bearer {}", jwt_with_roles(USER_B, roles)))
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .status()
}

#[tokio::test]
async fn only_administrators_verify_third_party_clients() {
    let _g = ENV.lock().await;
    set_env();
    let conn = db().await;
    clients(&conn).await;
    pair(&conn, "app-x", USER).await;
    let app = app(conn.clone());
    assert_eq!(list(&app, USER).await[0]["verified"], false);

    assert_eq!(set_verified(&app, &[WRITER], "app-x", true).await, StatusCode::FORBIDDEN);
    assert_eq!(list(&app, USER).await[0]["verified"], false);

    assert_eq!(set_verified(&app, &[ADMIN], "app-x", true).await, StatusCode::NO_CONTENT);
    assert_eq!(list(&app, USER).await[0]["verified"], true);
    let by: Option<String> = conn
        .query_one(Statement::from_string(
            DatabaseBackend::Postgres,
            "SELECT verified_by FROM oauth_clients WHERE client_id = 'app-x'",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "verified_by")
        .unwrap();
    assert_eq!(by.as_deref(), Some(USER_B));

    for id in ["cms-admin", "unknown"] {
        assert_eq!(set_verified(&app, &[ADMIN], id, true).await, StatusCode::NOT_FOUND, "{id}");
    }

    assert_eq!(set_verified(&app, &[ADMIN], "app-x", false).await, StatusCode::NO_CONTENT);
    assert_eq!(list(&app, USER).await[0]["verified"], false);
}
