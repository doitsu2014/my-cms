//! Axum adapter for the AI domain: thin handlers and mount registrations.

use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::DefaultBodyLimit,
    http::{header::CONTENT_TYPE, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use domain_interface::{AuthenticatedActor, DomainContext, Mount, RouteRegistration};

use crate::{
    domain::{config::AiConfigState, error::AiError, response::ErrorResponse},
    handlers::{self, AiApiState},
    infra::{
        db_settings_store::DbSettingsStore, http_provider_client::HttpProviderClient,
        pg_rate_limiter::PgRateLimiter, secret_cipher::SecretCryptoCipher,
    },
    ports::{CredentialCipher, ProviderClient},
};

/// Builds the production state from the shared context and loaded AI config.
pub fn production_state(ctx: &DomainContext, config: Arc<AiConfigState>) -> AiApiState {
    let conn = ctx.conn.clone();
    let store = Arc::new(DbSettingsStore::new(conn.clone()));
    let limiter = Arc::new(PgRateLimiter::new(conn.clone()));
    let provider = HttpProviderClient::new(config.transport())
        .ok()
        .map(|client| Arc::new(client) as Arc<dyn ProviderClient>);
    let cipher = config
        .key_ring()
        .cloned()
        .map(|ring| Arc::new(SecretCryptoCipher::new(ring)) as Arc<dyn CredentialCipher>);
    AiApiState {
        conn,
        config,
        provider,
        limiter,
        store,
        cipher,
    }
}

fn error_response(error: AiError) -> Response {
    let projection = ErrorResponse::from_ai_error(&error);
    let status =
        StatusCode::from_u16(projection.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = serde_json::to_vec(&projection.body).unwrap_or_else(|_| b"{}".to_vec());
    let mut builder = Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json");
    if let Some(retry_after) = projection.retry_after.as_deref() {
        builder = builder.header("Retry-After", retry_after);
    }
    builder
        .body(axum::body::Body::from(body))
        .unwrap_or_else(|_| Response::new(axum::body::Body::empty()))
}

async fn get_settings(Extension(state): Extension<AiApiState>) -> Response {
    match handlers::settings::get_settings(&state).await {
        Ok(view) => Json(view).into_response(),
        Err(error) => error_response(error),
    }
}

async fn put_settings(
    Extension(state): Extension<AiApiState>,
    Extension(actor): Extension<AuthenticatedActor>,
    body: Bytes,
) -> Response {
    match handlers::settings::update_settings(&state, &actor, &body).await {
        Ok(view) => Json(view).into_response(),
        Err(error) => error_response(error),
    }
}

async fn get_models(Extension(state): Extension<AiApiState>) -> Response {
    match handlers::models::fetch_models(&state).await {
        Ok(response) => Json(response).into_response(),
        Err(error) => error_response(error),
    }
}

async fn post_suggestion(
    Extension(state): Extension<AiApiState>,
    Extension(actor): Extension<AuthenticatedActor>,
    body: Bytes,
) -> Response {
    match handlers::suggestions::suggest(&state, &actor, &body).await {
        Ok(response) => Json(response).into_response(),
        Err(error) => error_response(error),
    }
}

fn administrator_router() -> Router<DomainContext> {
    Router::new()
        .route("/ai/settings", get(get_settings).put(put_settings))
        .route("/ai/models", get(get_models))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

fn protected_router() -> Router<DomainContext> {
    Router::new()
        .route("/ai/suggestions", post(post_suggestion))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

/// Builds route registrations with the given state (used by tests and `routes`).
pub fn routes_with_state(state: AiApiState) -> Vec<RouteRegistration> {
    vec![
        RouteRegistration {
            mount: Mount::Administrator,
            router: administrator_router().layer(Extension(state.clone())),
            prefix: "/ai",
        },
        RouteRegistration {
            mount: Mount::Protected,
            router: protected_router().layer(Extension(state)),
            prefix: "/ai/suggestions",
        },
    ]
}

/// Builds the production route registrations for the given domain context and AI config.
pub fn routes(ctx: &DomainContext, config: Arc<AiConfigState>) -> Vec<RouteRegistration> {
    routes_with_state(production_state(ctx, config))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        handlers::test_support::{
            settings_record, stub_domain_context, test_actor, test_state, FakeLimiter,
            FakeProvider, FakeStore,
        },
        ports::SettingsStore,
    };
    use axum::{
        body::Body,
        http::{HeaderMap, Method, Request},
        Router,
    };
    use tower::ServiceExt;

    fn state_with_fakes(
        record: Option<crate::domain::settings::ProviderSettingsRecord>,
        provider: Arc<FakeProvider>,
        limiter: Arc<FakeLimiter>,
        cipher: bool,
        config_available: bool,
    ) -> AiApiState {
        let store: Arc<dyn SettingsStore> = match record {
            Some(record) => Arc::new(FakeStore::with_record(record)),
            None => Arc::new(FakeStore::empty()),
        };
        test_state(
            store,
            limiter,
            Some(provider),
            crate::handlers::test_support::test_config(config_available),
            cipher,
        )
    }

    fn router_for(state: AiApiState, mount: Mount) -> Router {
        let registration = routes_with_state(state)
            .into_iter()
            .find(|registration| registration.mount == mount)
            .expect("route registration");
        registration.router.with_state(stub_domain_context())
    }

    async fn call(
        app: &Router,
        method: Method,
        uri: &str,
        actor: &AuthenticatedActor,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, HeaderMap, String) {
        let payload = body.map(|value| value.to_string()).unwrap_or_default();
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(payload))
            .expect("request");
        request.extensions_mut().insert(actor.clone());
        let response = app.clone().oneshot(request).await.expect("response");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    #[test]
    fn routes_register_on_administrator_and_protected_mounts() {
        let state = state_with_fakes(
            None,
            Arc::new(FakeProvider::new(Ok(vec![]), Ok("x".into()))),
            Arc::new(FakeLimiter::new(10, 30)),
            true,
            true,
        );
        let routes = routes_with_state(state);
        assert_eq!(routes.len(), 2);
        assert!(routes
            .iter()
            .any(|route| route.mount == Mount::Administrator && route.prefix == "/ai"));
        assert!(routes
            .iter()
            .any(|route| route.mount == Mount::Protected && route.prefix == "/ai/suggestions"));
    }

    #[tokio::test]
    async fn settings_routes_return_metadata_and_validation_errors_without_secrets() {
        let state = state_with_fakes(
            Some(settings_record(Some("sk-route-secret"), "gpt-5")),
            Arc::new(FakeProvider::new(Ok(vec![]), Ok("x".into()))),
            Arc::new(FakeLimiter::new(10, 30)),
            true,
            true,
        );
        let app = router_for(state, Mount::Administrator);
        let admin = test_actor("admin-1");

        let (status, _, body) = call(&app, Method::GET, "/ai/settings", &admin, None).await;
        assert_eq!(status, StatusCode::OK);
        let json: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(json["provider"], "openai");
        assert_eq!(json["hasCredential"], true);
        assert_eq!(json["keyStorageAvailable"], true);
        assert!(!body.contains("sk-route-secret"));

        let (status, _, body) = call(
            &app,
            Method::PUT,
            "/ai/settings",
            &admin,
            Some(serde_json::json!({"provider":"openai","endpointUrl":"https://api.openai.com/v1","extra":1})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(json["errorCode"], "AI_VALIDATION_ERROR");
        assert!(json["message"].is_string());

        let (status, _, body) = call(
            &app,
            Method::PUT,
            "/ai/settings",
            &admin,
            Some(serde_json::json!({
                "provider":"openai",
                "endpointUrl":"https://api.openai.com/v1",
                "model":"gpt-5",
                "apiKey":"sk-new-route-secret"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(!body.contains("sk-new-route-secret"));
        let json: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(json["hasCredential"], true);
    }

    #[tokio::test]
    async fn models_route_returns_not_configured_without_credential() {
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("x".into())));
        let state = state_with_fakes(
            Some(settings_record(None, "gpt-5")),
            provider.clone(),
            Arc::new(FakeLimiter::new(10, 30)),
            true,
            true,
        );
        let app = router_for(state, Mount::Administrator);
        let admin = test_actor("admin-1");
        let (status, _, body) = call(&app, Method::GET, "/ai/models", &admin, None).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let json: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(json["errorCode"], "AI_NOT_CONFIGURED");
        assert_eq!(
            provider
                .list_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );
    }

    #[tokio::test]
    async fn suggestions_route_rejects_missing_consent_and_unknown_fields() {
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("Should not run.".into())));
        let limiter = Arc::new(FakeLimiter::new(10, 30));
        let state = state_with_fakes(
            Some(settings_record(Some("sk-key"), "gpt-5")),
            provider.clone(),
            limiter.clone(),
            true,
            true,
        );
        let app = router_for(state, Mount::Protected);
        let writer = test_actor("writer-1");

        let (status, _, body) = call(
            &app,
            Method::POST,
            "/ai/suggestions",
            &writer,
            Some(serde_json::json!({
                "field":"article_body",
                "contextBefore":"draft text",
                "contextAfter":"",
                "draftConsent":false
            })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let json: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(json["errorCode"], "DRAFT_CONSENT_REQUIRED");
        assert_eq!(
            json["message"],
            "Explicit consent is required before sending draft text to the AI provider."
        );
        assert_eq!(
            provider
                .suggest_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        assert_eq!(limiter.calls.load(std::sync::atomic::Ordering::SeqCst), 0);

        let (status, _, body) = call(
            &app,
            Method::POST,
            "/ai/suggestions",
            &writer,
            Some(serde_json::json!({"field":"article_body","contextBefore":"x","draftConsent":true,"extra":1})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(json["errorCode"], "AI_VALIDATION_ERROR");
        assert_eq!(
            provider
                .suggest_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );
    }

    #[tokio::test]
    async fn suggestions_route_returns_normalized_suggestion_and_rate_limit_with_retry_header() {
        let provider = Arc::new(FakeProvider::new(
            Ok(vec![]),
            Ok("First sentence. Second sentence.".into()),
        ));
        let limiter = Arc::new(FakeLimiter::new(10, 37));
        let state = state_with_fakes(
            Some(settings_record(Some("sk-route-secret"), "gpt-5")),
            provider.clone(),
            limiter,
            true,
            true,
        );
        let app = router_for(state, Mount::Protected);
        let writer = test_actor("writer-1");
        let request = serde_json::json!({
            "field":"article_body",
            "contextBefore":"private draft before",
            "contextAfter":"private draft after",
            "draftConsent":true
        });
        for _ in 0..10 {
            let (status, _, body) = call(
                &app,
                Method::POST,
                "/ai/suggestions",
                &writer,
                Some(request.clone()),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let json: serde_json::Value = serde_json::from_str(&body).expect("json");
            assert_eq!(json["suggestion"], "First sentence.");
            assert!(!body.contains("sk-route-secret"));
            assert!(!body.contains("private draft"));
        }
        assert_eq!(
            provider
                .suggest_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            10
        );

        let (status, headers, body) = call(
            &app,
            Method::POST,
            "/ai/suggestions",
            &writer,
            Some(request),
        )
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            headers.get("retry-after").and_then(|v| v.to_str().ok()),
            Some("37")
        );
        let json: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(json["errorCode"], "AI_RATE_LIMITED");
        assert_eq!(json["retryAfterSeconds"], 37);
        assert_eq!(
            json["message"],
            "Too many AI suggestion requests. Try again in 37 seconds."
        );
        assert_eq!(
            provider
                .suggest_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            10
        );
        assert!(!body.contains("sk-route-secret"));
        assert!(!body.contains("private draft"));
    }
}
