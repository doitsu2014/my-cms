use tokio::sync::Mutex;

static ENV: Mutex<()> = Mutex::const_new(());

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use domain_auth::oauth_secrets::oauth_key_from_env;
use serde_json::json;
use tower::ServiceExt;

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
    let (log_buf, _log) = capture_logs();
    let _roles = mock_roles(true).await;
    let conn = db().await;
    let app = router(conn).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let verifier = "pkce-verifier-plain-43-chars-minimum-ok";
    let challenge = s256(verifier);
    let token = jwt_for(USER);
    let code = authorize_and_consent(&app, &client_id, &challenge, &token).await;

    let token_body = code_grant_body(&code, &client_id, verifier);
    let res = exchange_code(&app, &token_body).await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    let access = body["access_token"].as_str().unwrap().to_string();
    let refresh = body["refresh_token"].as_str().unwrap().to_string();
    assert_eq!(access.split('.').count(), 1);
    assert!(!access.starts_with("eyJ"));

    let reuse = exchange_code(&app, &token_body).await;
    assert_eq!(reuse.status(), StatusCode::BAD_REQUEST);

    let res = common::refresh(&app, &client_id, &refresh).await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    let new_refresh = body["refresh_token"].as_str().unwrap().to_string();
    let new_access = body["access_token"].as_str().unwrap().to_string();

    let old = common::refresh(&app, &client_id, &refresh).await;
    assert_eq!(old.status(), StatusCode::BAD_REQUEST);

    let _ = oauth_key_from_env().unwrap();
    let res = revoke(&app, &new_access).await;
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

/// Exactly one of two responses is 200; the other is 400 `invalid_grant`.
async fn assert_one_success(a: axum::response::Response, b: axum::response::Response) {
    let mut statuses = [a.status(), b.status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::BAD_REQUEST]);
    let loser = if a.status() == StatusCode::OK { b } else { a };
    assert_eq!(json_body(loser).await["error"], "invalid_grant");
}

#[tokio::test]
async fn concurrent_code_exchange_succeeds_once() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let verifier = "pkce-verifier-plain-43-chars-minimum-ok";
    let code = authorize_and_consent(&app, &client_id, &s256(verifier), &jwt_for(USER)).await;
    let body = code_grant_body(&code, &client_id, verifier);
    let (a, b) = tokio::join!(exchange_code(&app, &body), exchange_code(&app, &body));
    assert_one_success(a, b).await;
}

#[tokio::test]
async fn concurrent_refresh_succeeds_once() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let (client_id, _access, refresh_token) = obtain_pair(&app).await;
    let (a, b) = tokio::join!(
        refresh(&app, &client_id, &refresh_token),
        refresh(&app, &client_id, &refresh_token)
    );
    assert_one_success(a, b).await;
}

#[tokio::test]
async fn refresh_requires_same_client_id() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let (_client_id, _access, refresh_token) = obtain_pair(&app).await;
    let other = register_client(&app, "http://127.0.0.1/cb").await;
    let res = refresh(&app, &other, &refresh_token).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(res).await["error"], "invalid_grant");
    let res = post_form(
        &app,
        "/oauth/token",
        format!("grant_type=refresh_token&refresh_token={refresh_token}"),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST, "missing client_id is refused");
}

#[tokio::test]
async fn refresh_denied_after_role_removed() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let (client_id, _access, refresh_token) = obtain_pair(&app).await;
    let _no_roles = mock_roles(false).await;
    let res = refresh(&app, &client_id, &refresh_token).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(res).await["error"], "invalid_grant");
}

#[tokio::test]
async fn revoking_refresh_revokes_linked_access() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let conn = db().await;
    let app = router(conn.clone()).await;
    let (_client_id, access, refresh_token) = obtain_pair(&app).await;
    let key = oauth_key_from_env().unwrap();
    let live = domain_auth::oauth::store::verify_access_token(&conn, &key, &access, RESOURCE)
        .await
        .unwrap();
    assert!(live.is_some(), "access token works before the revoke");
    assert_eq!(revoke(&app, &refresh_token).await.status(), StatusCode::OK);
    let after = domain_auth::oauth::store::verify_access_token(&conn, &key, &access, RESOURCE)
        .await
        .unwrap();
    assert!(after.is_none(), "revoking the refresh token revokes its access token");
}
