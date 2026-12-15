use tokio::sync::Mutex;

static ENV: Mutex<()> = Mutex::const_new(());

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use domain_auth::oauth_secrets::oauth_key_from_env;
use domain_auth::testing as store;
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
    assert_eq!(body["scopes_supported"][0], "mcp:read");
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
    let live = store::verify_access_token(&conn, &key, &access, RESOURCE)
        .await
        .unwrap();
    assert!(live.is_some(), "access token works before the revoke");
    assert_eq!(revoke(&app, &refresh_token).await.status(), StatusCode::OK);
    let after = store::verify_access_token(&conn, &key, &access, RESOURCE)
        .await
        .unwrap();
    assert!(after.is_none(), "revoking the refresh token revokes its access token");
}

async fn get_with_bearer(app: &axum::Router, uri: &str) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header("authorization", format!("Bearer {}", jwt_for(USER)))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn register_body(app: &axum::Router, body: serde_json::Value) -> StatusCode {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/register")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

fn query_pairs(location: &str) -> Vec<(String, String)> {
    url::Url::parse(location)
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

#[tokio::test]
async fn authorize_never_redirects_to_unregistered_uri() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let res = get_with_bearer(
        &app,
        &format!(
            "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=https://evil.example/cb&scope=mcp:read&resource=https://wrong.example/mcp&code_challenge=abc&code_challenge_method=S256"
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert!(res.headers().get("location").is_none());
    let res = get_with_bearer(
        &app,
        "/oauth/authorize?response_type=code&client_id=unknown-client&redirect_uri=https://evil.example/cb&scope=mcp:read&code_challenge=abc&code_challenge_method=S256",
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert!(res.headers().get("location").is_none());
}

#[tokio::test]
async fn redirects_preserve_existing_query() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let redirect = "http://127.0.0.1/cb?x=1";
    let client_id = register_client(&app, redirect).await;
    let state = "a&b c";
    let q = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("response_type", "code")
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", redirect)
        .append_pair("scope", "mcp:read")
        .append_pair("resource", RESOURCE)
        .append_pair("code_challenge", "abc")
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        .finish();
    let res = get_with_bearer(&app, &format!("/oauth/authorize?{q}")).await;
    assert_eq!(res.status(), StatusCode::OK);
    let csrf = csrf_cookie(&res);
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", redirect)
        .append_pair("scope", "mcp:read")
        .append_pair("resource", RESOURCE)
        .append_pair("code_challenge", "abc")
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        .append_pair("csrf", &csrf)
        .append_pair("decision", "allow")
        .finish();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/authorize")
                .header("content-type", "application/x-www-form-urlencoded")
                .header("authorization", format!("Bearer {}", jwt_for(USER)))
                .header("cookie", format!("oauth_csrf={csrf}"))
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let loc = forward_url_from_granted(&text_body(res).await);
    let pairs = query_pairs(&loc);
    assert!(pairs.contains(&("x".into(), "1".into())));
    assert!(pairs.iter().any(|(k, v)| k == "code" && !v.is_empty()));
    assert!(pairs.contains(&("state".into(), state.into())));
}

#[tokio::test]
async fn register_rejects_unsafe_redirect_uris() {
    let _g = ENV.lock().await;
    set_env();
    let app = router(db().await).await;
    let long = format!("https://client.example/{}", "a".repeat(2049));
    let eleven: Vec<String> = (0..11).map(|i| format!("https://c.example/{i}")).collect();
    for uris in [
        json!(["javascript:alert(1)"]),
        json!(["http://evil.example/cb"]),
        json!(["https://a.example/cb#frag"]),
        json!(["/cb"]),
        json!(eleven),
        json!([long]),
    ] {
        let status = register_body(&app, json!({"redirect_uris": uris, "client_name": "c"})).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uris}");
    }
    let too_long_name = "n".repeat(101);
    let status = register_body(
        &app,
        json!({"redirect_uris": ["https://client.example/cb"], "client_name": too_long_name}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    for uri in [
        "http://127.0.0.1:5000/cb",
        "http://localhost/cb",
        "https://client.example/cb",
        "com.example.app:/cb",
    ] {
        let status = register_body(&app, json!({"redirect_uris": [uri], "client_name": "c"})).await;
        assert_eq!(status, StatusCode::CREATED, "{uri}");
    }
}

#[tokio::test]
async fn consent_page_escapes_and_shows_redirect_host() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"redirect_uris":["http://127.0.0.1/cb"],"client_name":"<script>x</script>'"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let client_id = json_body(res).await["client_id"].as_str().unwrap().to_string();
    let res = get_with_bearer(&app, &authorize_uri(&client_id, "abc")).await;
    assert_eq!(res.status(), StatusCode::OK);
    let html = text_body(res).await;
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("&#39;"));
    assert!(!html.contains("<script>"));
    assert!(html.contains("127.0.0.1"));
    assert!(html.contains("not verified"));
}

#[tokio::test]
async fn consent_post_rejects_foreign_origin() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let res = get_with_bearer(&app, &authorize_uri(&client_id, "abc")).await;
    let csrf = csrf_cookie(&res);
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/authorize")
                .header("content-type", "application/x-www-form-urlencoded")
                .header("origin", "https://evil.example")
                .header("authorization", format!("Bearer {}", jwt_for(USER)))
                .header("cookie", format!("oauth_csrf={csrf}"))
                .body(Body::from(format!(
                    "{}&csrf={csrf}&decision=allow",
                    consent_fields(&client_id, "abc")
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(res.headers().get("location").is_none());
}

#[tokio::test]
async fn consent_post_without_session_redirects_with_query() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/authorize")
                .header("content-type", "application/x-www-form-urlencoded")
                .header("cookie", "oauth_csrf=nonce")
                .body(Body::from(format!(
                    "{}&csrf=nonce&decision=allow",
                    consent_fields(&client_id, "abc")
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);
    let loc = res.headers().get("location").unwrap().to_str().unwrap();
    assert!(loc.starts_with("/admin/login?"));
    let pairs = query_pairs(&format!("http://web.example{loc}"));
    let from = &pairs.iter().find(|(k, _)| k == "from").unwrap().1;
    assert!(from.starts_with("/oauth/authorize?"), "{from}");
    let inner = query_pairs(&format!("http://web.example{from}"));
    assert!(inner.contains(&("client_id".into(), client_id.clone())));
    assert!(inner.contains(&("redirect_uri".into(), "http://127.0.0.1/cb".into())));
    assert!(inner.contains(&("code_challenge".into(), "abc".into())));
}

#[tokio::test]
async fn consent_cookies_secure_on_https_issuer() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let conn = db().await;
    std::env::set_var("OAUTH_ISSUER", "https://cms.example");
    let https_app = router(conn.clone()).await;
    set_env();
    let http_app = router(conn).await;
    let client_id = register_client(&http_app, "http://127.0.0.1/cb").await;
    let res = get_with_bearer(&https_app, &authorize_uri(&client_id, "abc")).await;
    assert_eq!(res.status(), StatusCode::OK);
    let cookie = res.headers().get("set-cookie").unwrap().to_str().unwrap();
    assert!(cookie.starts_with("oauth_csrf="));
    assert!(cookie.contains("; Secure"), "{cookie}");
    let res = get_with_bearer(&http_app, &authorize_uri(&client_id, "abc")).await;
    let cookie = res.headers().get("set-cookie").unwrap().to_str().unwrap();
    assert!(!cookie.contains("Secure"), "{cookie}");
}

async fn post_session(
    app: &axum::Router,
    origin: Option<&str>,
    token: &str,
    return_to: &str,
) -> axum::response::Response {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("access_token", token)
        .append_pair("return_to", return_to)
        .finish();
    let mut req = Request::builder()
        .method("POST")
        .uri("/oauth/session")
        .header("content-type", "application/x-www-form-urlencoded");
    if let Some(origin) = origin {
        req = req.header("origin", origin);
    }
    app.clone()
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn session_handoff_sets_cookie_and_redirects() {
    let _g = ENV.lock().await;
    set_env();
    let conn = db().await;
    let app = router(conn.clone()).await;
    let return_to = "/oauth/authorize?client_id=c&state=a%26b";
    let res = post_session(&app, Some(ISSUER), &jwt_for(USER), return_to).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers().get("location").unwrap(), return_to);
    let cookie = res.headers().get("set-cookie").unwrap().to_str().unwrap();
    for part in ["oauth_session=", "HttpOnly", "Path=/oauth", "SameSite=Lax", "Max-Age=600"] {
        assert!(cookie.contains(part), "{part} in {cookie}");
    }
    assert!(!cookie.contains("Secure"), "{cookie}");

    std::env::set_var("OAUTH_ISSUER", "https://cms.example");
    let https_app = router(conn).await;
    set_env();
    let res = post_session(&https_app, Some("https://cms.example"), &jwt_for(USER), return_to).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let cookie = res.headers().get("set-cookie").unwrap().to_str().unwrap();
    assert!(cookie.contains("; Secure"), "{cookie}");
}

#[tokio::test]
async fn session_handoff_rejects_bad_origin_return_to_and_token() {
    let _g = ENV.lock().await;
    set_env();
    let app = router(db().await).await;
    let ok_return = "/oauth/authorize?client_id=c";
    let token = jwt_for(USER);
    let cases = [
        (None, token.as_str(), ok_return, StatusCode::FORBIDDEN),
        (Some("https://evil.example"), token.as_str(), ok_return, StatusCode::FORBIDDEN),
        (Some(ISSUER), token.as_str(), "https://evil.example/", StatusCode::BAD_REQUEST),
        (Some(ISSUER), token.as_str(), "/admin", StatusCode::BAD_REQUEST),
        (Some(ISSUER), "not.a.jwt", ok_return, StatusCode::UNAUTHORIZED),
    ];
    for (origin, token, return_to, expected) in cases {
        let res = post_session(&app, origin, token, return_to).await;
        assert_eq!(res.status(), expected, "{origin:?} {return_to}");
        assert!(res.headers().get("set-cookie").is_none());
        assert!(res.headers().get("location").is_none());
    }
}

#[tokio::test]
async fn authorize_with_session_cookie_shows_consent() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let session = format!("oauth_session={}", jwt_for(USER));
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(authorize_uri(&client_id, "abc"))
                .header("cookie", &session)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let csrf = csrf_cookie(&res);
    let html = text_body(res).await;
    assert!(html.contains(r#"<form method="post" action="/oauth/authorize">"#));

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/authorize")
                .header("content-type", "application/x-www-form-urlencoded")
                .header("origin", ISSUER)
                .header("cookie", format!("{session}; oauth_csrf={csrf}"))
                .body(Body::from(format!(
                    "{}&csrf={csrf}&decision=allow",
                    consent_fields(&client_id, "abc")
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let cleared = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|c| c.starts_with("oauth_session=;") && c.contains("Max-Age=0"));
    assert!(cleared, "oauth_session is cleared after the code is issued");
}

// ---- UX P1 (unit 4): branded pages, CSP, S3 consent, S4 access granted, S1a client name ----

fn header_str(res: &axum::response::Response, name: &str) -> String {
    res.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// Every `/oauth/authorize` and `/oauth/session` response: never `text/plain` (AC16).
fn assert_not_plain(res: &axum::response::Response) {
    assert!(
        !header_str(res, "content-type").starts_with("text/plain"),
        "text/plain on a browser OAuth response ({})",
        res.status()
    );
}

/// A branded page: HTML, strict CSP without `form-action`, not frameable (AC16b).
fn assert_page(res: &axum::response::Response) {
    assert_not_plain(res);
    assert!(header_str(res, "content-type").starts_with("text/html"));
    let csp = header_str(res, "content-security-policy");
    for part in [
        "default-src 'none'",
        "style-src 'unsafe-inline'",
        "frame-ancestors 'none'",
        "base-uri 'none'",
    ] {
        assert!(csp.contains(part), "{part} in {csp}");
    }
    assert!(!csp.contains("form-action"), "{csp}");
    assert_eq!(header_str(res, "x-frame-options"), "DENY");
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('\'', "&#39;")
}

/// An S5 page with the UX table's exact title and message; returns the body.
async fn error_case(
    res: axum::response::Response,
    status: StatusCode,
    title: &str,
    message: &str,
) -> String {
    assert_eq!(res.status(), status, "{title}");
    assert_page(&res);
    let html = text_body(res).await;
    assert!(html.contains(&esc(title)), "{title} in {html}");
    assert!(html.contains(&esc(message)), "{message} in {html}");
    html
}

async fn get_anonymous(app: &axum::Router, uri: &str) -> axum::response::Response {
    app.clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn register_named(app: &axum::Router, name: &str) -> String {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"redirect_uris": ["http://127.0.0.1/cb"], "client_name": name})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    json_body(res).await["client_id"].as_str().unwrap().to_string()
}

/// POST the consent form with a valid CSRF pair for `decision`.
async fn consent_post(
    app: &axum::Router,
    client_id: &str,
    state: &str,
    decision: &str,
) -> axum::response::Response {
    let uri = format!("{}&state={state}", authorize_uri(client_id, "abc"));
    let res = get_with_bearer(app, &uri).await;
    assert_eq!(res.status(), StatusCode::OK);
    let csrf = csrf_cookie(&res);
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/authorize")
                .header("content-type", "application/x-www-form-urlencoded")
                .header("origin", ISSUER)
                .header("authorization", format!("Bearer {}", jwt_for(USER)))
                .header("cookie", format!("oauth_csrf={csrf}"))
                .body(Body::from(format!(
                    "{}&state={state}&csrf={csrf}&decision={decision}",
                    consent_fields(client_id, "abc")
                )))
                .unwrap(),
        )
        .await
        .unwrap()
}

fn login_pairs(location: &str) -> Vec<(String, String)> {
    query_pairs(&format!("http://login.test{location}"))
}

#[tokio::test]
async fn client_name_rides_on_the_login_redirect_as_text() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let conn = db().await;
    let app = router(conn.clone()).await;
    let client_id = register_named(&app, "<script>x</script>").await;
    let res = get_anonymous(&app, &authorize_uri(&client_id, "abc")).await;
    assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_not_plain(&res);
    let loc = header_str(&res, "location");
    assert!(loc.contains("&client_name=%3Cscript%3Ex%3C%2Fscript%3E"), "{loc}");
    let pairs = login_pairs(&loc);
    let name = pairs.iter().find(|(k, _)| k == "client_name").unwrap();
    assert_eq!(name.1, "<script>x</script>");
    let from = pairs.iter().find(|(k, _)| k == "from").unwrap();
    assert!(!from.1.contains("client_name"), "client_name stays outside from");

    let long = "n".repeat(150);
    store::insert_client(&conn, "long-name-client", &long, &["http://127.0.0.1/cb".into()])
        .await
        .unwrap();
    let res = get_anonymous(&app, &authorize_uri("long-name-client", "abc")).await;
    let pairs = login_pairs(&header_str(&res, "location"));
    let name = pairs.iter().find(|(k, _)| k == "client_name").unwrap();
    assert_eq!(name.1.chars().count(), 100);
}

#[tokio::test]
async fn consent_page_is_plain_language_and_flag_aware() {
    let _g = ENV.lock().await;
    set_env();
    std::env::remove_var("MCP_MUTATIONS_ENABLED");
    let _roles = mock_roles(true).await;
    let conn = db().await;
    for (flag, drafts) in [(None, false), (Some("true"), true)] {
        match flag {
            Some(v) => std::env::set_var("MCP_MUTATIONS_ENABLED", v),
            None => std::env::remove_var("MCP_MUTATIONS_ENABLED"),
        }
        let app = router(conn.clone()).await;
        let client_id = register_named(&app, "Claude Desktop").await;
        let res = get_with_bearer(&app, &authorize_uri(&client_id, "abc")).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_page(&res);
        let html = text_body(res).await;
        for part in [
            "Claude Desktop",
            "not verified",
            "127.0.0.1",
            "Signed in as",
            "w@example.com",
            "Not you?",
            "switch=1",
            "Read content",
            r#"value="allow""#,
            r#"value="deny""#,
        ] {
            assert!(html.contains(part), "{part} in consent page");
        }
        assert_eq!(html.contains("Create and edit drafts"), drafts, "{flag:?}");
        let details_start = html.find("<details>").unwrap();
        let details_end = html.find("</details>").unwrap();
        let outside: String = format!("{}{}", &html[..details_start], &html[details_end..])
            .lines()
            .filter(|l| !l.starts_with(r#"<input type="hidden""#))
            .collect();
        for banned in ["<link", "<script", "src=", "http://", "https://"] {
            assert!(!outside.contains(banned), "{banned} outside details");
        }
    }
    std::env::remove_var("MCP_MUTATIONS_ENABLED");
}

#[tokio::test]
async fn allow_returns_access_granted_page_and_deny_redirects() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let client_id = register_named(&app, "Claude Desktop").await;
    let res = consent_post(&app, &client_id, "st1", "allow").await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_page(&res);
    assert_eq!(header_str(&res, "cache-control"), "no-store");
    assert_eq!(header_str(&res, "referrer-policy"), "no-referrer");
    let cleared = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|c| c.starts_with("oauth_session=;") && c.contains("Max-Age=0"));
    assert!(cleared, "oauth_session is cleared");
    let html = text_body(res).await;
    assert!(html.contains(r#"<meta http-equiv="refresh" content="1;url="#));
    assert!(html.contains("Return to app now"));
    let forward = forward_url_from_granted(&html);
    assert!(forward.starts_with("http://127.0.0.1/cb?"), "{forward}");
    let escaped = forward.replace('&', "&amp;");
    assert!(html.contains(&format!(r#"href="{escaped}">Return to app now"#)));
    let pairs = query_pairs(&forward);
    assert!(pairs.contains(&("state".into(), "st1".into())));
    let code = pairs.iter().find(|(k, _)| k == "code").unwrap().1.clone();
    let body = format!(
        "grant_type=authorization_code&code={code}&redirect_uri=http://127.0.0.1/cb&client_id={client_id}&code_verifier=wrong&resource={RESOURCE}"
    );
    // The code is bound to the PKCE challenge "abc": a wrong verifier burns it, and a
    // second redeem of the same code is refused.
    assert_eq!(exchange_code(&app, &body).await.status(), StatusCode::BAD_REQUEST);
    assert_eq!(exchange_code(&app, &body).await.status(), StatusCode::BAD_REQUEST);

    let res = consent_post(&app, &client_id, "st2", "deny").await;
    assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);
    let loc = header_str(&res, "location");
    let pairs = query_pairs(&loc);
    assert!(loc.starts_with("http://127.0.0.1/cb?"), "{loc}");
    assert!(pairs.contains(&("error".into(), "access_denied".into())));
    assert!(pairs.contains(&("state".into(), "st2".into())));
}

#[tokio::test]
async fn granted_code_redeems_exactly_once() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let app = router(db().await).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let verifier = "pkce-verifier-plain-43-chars-minimum-ok";
    let code = authorize_and_consent(&app, &client_id, &s256(verifier), &jwt_for(USER)).await;
    let body = code_grant_body(&code, &client_id, verifier);
    assert_eq!(exchange_code(&app, &body).await.status(), StatusCode::OK);
    assert_eq!(exchange_code(&app, &body).await.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn error_pages_use_the_branded_template() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(false).await;
    let conn = db().await;
    let app = router(conn.clone()).await;
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;

    let unknown = "/oauth/authorize?response_type=code&client_id=nope&redirect_uri=http://127.0.0.1/unknown-cb&scope=mcp:read&code_challenge=abc&code_challenge_method=S256";
    let html = error_case(
        get_with_bearer(&app, unknown).await,
        StatusCode::BAD_REQUEST,
        "This link isn't valid",
        "The app sent an authorization request this CMS doesn't recognise. Start the connection again from your app.",
    )
    .await;
    assert!(!html.contains("unknown-cb") && !html.contains("class=\"btn"));
    let mismatch = format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=http://127.0.0.1/evil-cb&scope=mcp:read&resource={RESOURCE}&code_challenge=abc&code_challenge_method=S256"
    );
    let html = error_case(
        get_with_bearer(&app, &mismatch).await,
        StatusCode::BAD_REQUEST,
        "This link isn't valid",
        "Start the connection again from your app.",
    )
    .await;
    assert!(!html.contains("evil-cb") && !html.contains("class=\"btn"));

    let html = error_case(
        get_with_bearer(&app, &authorize_uri(&client_id, "abc")).await,
        StatusCode::FORBIDDEN,
        "You don't have access",
        "Your account needs the Writer or Administrator role to connect apps. Ask an administrator.",
    )
    .await;
    assert!(html.contains("Use another account") && html.contains("switch=1"));

    let _writer = mock_roles(true).await;
    let form = format!("{}&csrf=bad&decision=allow", consent_fields(&client_id, "abc"));
    for (origin, cookie) in [("https://evil.example", "oauth_csrf=bad"), (ISSUER, "oauth_csrf=other")] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/oauth/authorize")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .header("origin", origin)
                    .header("authorization", format!("Bearer {}", jwt_for(USER)))
                    .header("cookie", cookie)
                    .body(Body::from(form.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let html = error_case(
            res,
            StatusCode::FORBIDDEN,
            "This page expired",
            "For your security, reload the request from your app.",
        )
        .await;
        assert!(!html.contains("class=\"btn"));
    }

    let return_to = "/oauth/authorize?client_id=c";
    let html = error_case(
        post_session(&app, Some(ISSUER), "not.a.jwt", return_to).await,
        StatusCode::UNAUTHORIZED,
        "Your sign-in expired",
        "Sign in again to continue.",
    )
    .await;
    assert!(html.contains(r#"href="/admin/login?from=%2Foauth%2Fauthorize%3Fclient_id%3Dc">Sign in again"#));
    for res in [
        post_session(&app, Some("https://evil.example"), "x", return_to).await,
        post_session(&app, Some(ISSUER), "x", "/admin").await,
    ] {
        assert_page(&res);
    }

    // Forced store error after the client and redirect are verified: 500 with Retry.
    let res = get_with_bearer(&app, &authorize_uri(&client_id, "abc")).await;
    let csrf = csrf_cookie(&res);
    use sea_orm::ConnectionTrait;
    conn.execute_unprepared("DROP TABLE oauth_authorization_codes")
        .await
        .unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/authorize")
                .header("content-type", "application/x-www-form-urlencoded")
                .header("origin", ISSUER)
                .header("authorization", format!("Bearer {}", jwt_for(USER)))
                .header("cookie", format!("oauth_csrf={csrf}"))
                .body(Body::from(format!(
                    "{}&csrf={csrf}&decision=allow",
                    consent_fields(&client_id, "abc")
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    let html = error_case(
        res,
        StatusCode::INTERNAL_SERVER_ERROR,
        "Something went wrong",
        "Try again in a moment.",
    )
    .await;
    assert!(html.contains(r#"href="/oauth/authorize?"#) && html.contains(">Retry<"));
}

#[tokio::test]
async fn bursts_get_the_too_many_attempts_page() {
    let _g = ENV.lock().await;
    set_env();
    std::env::set_var("OAUTH_RATE_LIMIT_PER_MINUTE", "2");
    let app = router(db().await).await;
    let mut authorize = None;
    let mut session = None;
    for _ in 0..10 {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/oauth/authorize?response_type=code")
                    .header("x-forwarded-for", "198.51.100.90")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_not_plain(&res);
        if res.status() == StatusCode::TOO_MANY_REQUESTS {
            authorize = Some(res);
            break;
        }
    }
    for _ in 0..10 {
        let res = post_session(&app, Some(ISSUER), "x", "/oauth/authorize?client_id=c").await;
        assert_not_plain(&res);
        if res.status() == StatusCode::TOO_MANY_REQUESTS {
            session = Some(res);
            break;
        }
    }
    std::env::remove_var("OAUTH_RATE_LIMIT_PER_MINUTE");
    for res in [authorize.expect("authorize 429"), session.expect("session 429")] {
        error_case(
            res,
            StatusCode::TOO_MANY_REQUESTS,
            "Too many attempts",
            "Wait a minute, then try again.",
        )
        .await;
    }
}

// ---- UX P3 step 1 (unit 6): first-party cms-admin, resource binding, CORS ----

const ADMIN_CALLBACK: &str = "http://127.0.0.1:8989/admin/auth/callback";

fn admin_authorize_uri(challenge: &str, redirect: &str) -> String {
    let q = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("response_type", "code")
        .append_pair("client_id", "cms-admin")
        .append_pair("redirect_uri", redirect)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", "st-admin")
        .finish();
    format!("/oauth/authorize?{q}")
}

/// The Admin API user record a role lookup returns; `extra` overrides fields.
async fn mock_user(extra: serde_json::Value) -> wiremock::MockServer {
    use wiremock::matchers::{method, path_regex};
    let server = wiremock::MockServer::start().await;
    let mut user = json!({
        "id": USER, "email": "w@example.com", "deleted_at": null, "banned_until": null,
        "app_metadata": {"roles": ["my-headless-cms-writer"]}
    });
    for (k, v) in extra.as_object().unwrap() {
        user[k] = v.clone();
    }
    wiremock::Mock::given(method("GET"))
        .and(path_regex(r"/auth/v1/admin/users/.*"))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(user))
        .mount(&server)
        .await;
    std::env::set_var("SUPABASE_URL", server.uri());
    std::env::set_var("SUPABASE_INTERNAL_URL", server.uri());
    std::env::set_var("SUPABASE_SERVICE_ROLE_KEY", "service");
    server
}

/// The cms-admin code flow to a token pair: `(access, refresh, scope)`.
async fn admin_pair(app: &axum::Router) -> (String, String, String) {
    let verifier = "admin-pkce-verifier-plain-43-chars-minimum";
    let res = get_with_bearer(app, &admin_authorize_uri(&s256(verifier), ADMIN_CALLBACK)).await;
    assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);
    let loc = header_str(&res, "location");
    let code = query_pairs(&loc)
        .into_iter()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1;
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", &code)
        .append_pair("redirect_uri", ADMIN_CALLBACK)
        .append_pair("client_id", "cms-admin")
        .append_pair("code_verifier", verifier)
        .finish();
    let res = exchange_code(app, &body).await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    (
        body["access_token"].as_str().unwrap().to_string(),
        body["refresh_token"].as_str().unwrap().to_string(),
        body["scope"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn first_party_flag_comes_only_from_the_startup_upsert() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let conn = db().await;
    let app = router(conn.clone()).await;
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"redirect_uris": ["http://127.0.0.1/cb"], "client_name": "x", "first_party": true})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let client_id = json_body(res).await["client_id"].as_str().unwrap().to_string();
    let res = get_with_bearer(&app, &authorize_uri(&client_id, "abc")).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(text_body(res).await.contains(r#"value="allow""#), "consent page shown");

    use sea_orm::{ConnectionTrait, DatabaseBackend, Statement};
    let row = |id: String| {
        Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT first_party, redirect_uris FROM oauth_clients WHERE client_id = $1",
            [id.into()],
        )
    };
    let dcr = conn.query_one(row(client_id)).await.unwrap().unwrap();
    assert!(!dcr.try_get::<bool>("", "first_party").unwrap());
    let admin = conn.query_one(row("cms-admin".into())).await.unwrap().unwrap();
    assert!(admin.try_get::<bool>("", "first_party").unwrap());
    let uris: Vec<String> =
        serde_json::from_str(&admin.try_get::<String>("", "redirect_uris").unwrap()).unwrap();
    assert_eq!(uris, vec![ADMIN_CALLBACK.to_string()]);

    error_case(
        get_with_bearer(&app, &admin_authorize_uri("abc", "http://127.0.0.1:8989/elsewhere")).await,
        StatusCode::BAD_REQUEST,
        "This link isn't valid",
        "Start the connection again from your app.",
    )
    .await;
}

#[tokio::test]
async fn first_party_skips_consent_and_s4_but_not_the_role_check() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let conn = db().await;
    let app = router(conn.clone()).await;
    let res = get_with_bearer(&app, &admin_authorize_uri("abc", ADMIN_CALLBACK)).await;
    assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);
    assert!(res
        .headers()
        .get_all("set-cookie")
        .iter()
        .all(|c| !c.to_str().unwrap().starts_with("oauth_csrf=")));
    let loc = header_str(&res, "location");
    assert!(loc.starts_with(&format!("{ADMIN_CALLBACK}?")), "{loc}");
    let pairs = query_pairs(&loc);
    assert!(pairs.iter().any(|(k, v)| k == "code" && !v.is_empty()));
    assert!(pairs.contains(&("state".into(), "st-admin".into())));
    assert!(!text_body(res).await.contains("<form"));

    let anonymous = get_anonymous(&app, &admin_authorize_uri("abc", ADMIN_CALLBACK)).await;
    let loc = header_str(&anonymous, "location");
    assert!(loc.starts_with("/admin/login?from=") && !loc.contains("client_name"), "{loc}");

    let _nobody = mock_roles(false).await;
    error_case(
        get_with_bearer(&app, &admin_authorize_uri("abc", ADMIN_CALLBACK)).await,
        StatusCode::FORBIDDEN,
        "You don't have access",
        "Ask an administrator.",
    )
    .await;
}

#[tokio::test]
async fn admin_tokens_are_bound_to_the_api_audience() {
    let _g = ENV.lock().await;
    set_env();
    let _roles = mock_roles(true).await;
    let conn = db().await;
    let app = router(conn.clone()).await;
    let (access, refresh_token, scope) = admin_pair(&app).await;
    assert_eq!(scope, "cms:api");
    let key = oauth_key_from_env().unwrap();
    let api = domain_auth::verify_access_token(&conn, &key, &access, ISSUER, "cms:api").await;
    assert!(api.is_some(), "API audience");
    assert!(
        domain_auth::verify_access_token(&conn, &key, &access, RESOURCE, "mcp:read")
            .await
            .is_none(),
        "not an MCP token"
    );

    // AC35 server half: a revoked cms-admin refresh token is refused.
    assert_eq!(revoke(&app, &refresh_token).await.status(), StatusCode::OK);
    let res = common::refresh(&app, "cms-admin", &refresh_token).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(res).await, json!({"error": "invalid_grant"}));

    // AC24: a third-party client cannot ask for the API resource.
    let client_id = register_client(&app, "http://127.0.0.1/cb").await;
    let uri = format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=http://127.0.0.1/cb&scope=mcp:read&resource={ISSUER}&code_challenge=abc&code_challenge_method=S256&state=s"
    );
    let res = get_with_bearer(&app, &uri).await;
    assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);
    assert!(query_pairs(&header_str(&res, "location"))
        .contains(&("error".into(), "invalid_target".into())));
}

#[tokio::test]
async fn refresh_refused_for_banned_or_deleted_users() {
    let _g = ENV.lock().await;
    for extra in [
        json!({"banned_until": "2999-01-01T00:00:00Z"}),
        json!({"deleted_at": "2025-01-01T00:00:00Z"}),
    ] {
        set_env();
        let _ok = mock_user(json!({})).await;
        let app = router(db().await).await;
        let (client_id, _access, refresh_token) = obtain_pair(&app).await;
        let _blocked = mock_user(extra.clone()).await;
        let res = common::refresh(&app, &client_id, &refresh_token).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{extra}");
        assert_eq!(json_body(res).await, json!({"error": "invalid_grant"}));
    }
}

async fn cors_post(app: &axum::Router, uri: &str, origin: &str) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/x-www-form-urlencoded")
                .header("origin", origin)
                .body(Body::from("token=x"))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn cors_only_for_a_separate_web_origin() {
    let _g = ENV.lock().await;
    set_env();
    let conn = db().await;
    let same_origin = router(conn.clone()).await;
    for uri in ["/oauth/token", "/oauth/revoke"] {
        let res = cors_post(&same_origin, uri, ISSUER).await;
        assert!(
            res.headers().keys().all(|k| !k.as_str().starts_with("access-control-")),
            "{uri}"
        );
    }

    std::env::set_var("OAUTH_ISSUER", "https://cms.example.com");
    std::env::set_var("OAUTH_LOGIN_URL", "https://admin.example.com/admin/login");
    let split = router(conn).await;
    std::env::remove_var("OAUTH_LOGIN_URL");
    set_env();
    for uri in ["/oauth/token", "/oauth/revoke"] {
        let res = cors_post(&split, uri, "https://admin.example.com").await;
        assert_eq!(
            header_str(&res, "access-control-allow-origin"),
            "https://admin.example.com",
            "{uri}"
        );
        assert_eq!(header_str(&res, "access-control-allow-credentials"), "");
        let res = cors_post(&split, uri, "https://evil.example").await;
        assert_eq!(header_str(&res, "access-control-allow-origin"), "", "{uri}");
        let preflight = split
            .clone()
            .oneshot(
                Request::builder()
                    .method("OPTIONS")
                    .uri(uri)
                    .header("origin", "https://admin.example.com")
                    .header("access-control-request-method", "POST")
                    .header("access-control-request-headers", "content-type")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(preflight.status().is_success(), "{uri} {}", preflight.status());
        assert!(header_str(&preflight, "access-control-allow-methods").contains("POST"));
        assert_eq!(
            header_str(&preflight, "access-control-allow-origin"),
            "https://admin.example.com"
        );
    }
}
