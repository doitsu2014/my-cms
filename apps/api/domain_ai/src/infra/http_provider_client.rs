//! Server-side provider HTTP adapter with SSRF controls, bounded reads and secret isolation.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    header::{HeaderName, HeaderValue},
    redirect, Client, StatusCode,
};

use crate::{
    domain::{
        error::AiError,
        provider::{
            build_context_prompt, is_blocked_ip, normalize_endpoint, Provider, Transport,
            SUGGESTION_SYSTEM_PROMPT,
        },
    },
    ports::provider_client::{ProviderClient, ProviderTarget, SuggestionPrompt},
};

pub const MAX_MODEL_RESPONSE_BYTES: usize = 64 * 1024;
pub const MAX_SUGGESTION_RESPONSE_BYTES: usize = 16 * 1024;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Resolver that filters resolved addresses through the SSRF address policy.
#[derive(Debug, Clone)]
pub struct SsrfResolver {
    transport: Transport,
}

impl SsrfResolver {
    pub fn new(transport: Transport) -> Self {
        Self { transport }
    }
}

fn blocked_error() -> Box<dyn std::error::Error + Send + Sync> {
    Box::new(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        "blocked provider address",
    ))
}

async fn resolve_allowed(
    host: &str,
    transport: Transport,
) -> Result<Vec<SocketAddr>, Box<dyn std::error::Error + Send + Sync>> {
    let allow_loopback = transport == Transport::Loopback;
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_blocked_ip(ip, allow_loopback) {
            return Err(blocked_error());
        }
        return Ok(vec![SocketAddr::new(ip, 0)]);
    }
    let resolved = tokio::net::lookup_host((host, 0))
        .await
        .map_err(|_| blocked_error())?;
    let allowed: Vec<SocketAddr> = resolved
        .filter(|addr| !is_blocked_ip(addr.ip(), allow_loopback))
        .collect();
    if allowed.is_empty() {
        return Err(blocked_error());
    }
    Ok(allowed)
}

impl Resolve for SsrfResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        let transport = self.transport;
        Box::pin(async move {
            let addrs = resolve_allowed(&host, transport).await?;
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// Shared reqwest-backed provider client.
#[derive(Debug, Clone)]
pub struct HttpProviderClient {
    client: Client,
    transport: Transport,
}

impl HttpProviderClient {
    /// Builds the shared client with redirects disabled, 5 s connect and 20 s request timeout.
    pub fn new(transport: Transport) -> Result<Self, AiError> {
        Self::with_timeouts(transport, CONNECT_TIMEOUT, REQUEST_TIMEOUT)
    }

    /// Test constructor with explicit timeouts, same resolver and redirect policy.
    pub fn with_timeouts(
        transport: Transport,
        connect_timeout: Duration,
        request_timeout: Duration,
    ) -> Result<Self, AiError> {
        let client = Client::builder()
            .redirect(redirect::Policy::none())
            .connect_timeout(connect_timeout)
            .timeout(request_timeout)
            .dns_resolver(Arc::new(SsrfResolver::new(transport)))
            .build()
            .map_err(|_| AiError::ProviderError)?;
        Ok(Self { client, transport })
    }
}

fn status_class(status: StatusCode) -> &'static str {
    if status.is_server_error() {
        "5xx"
    } else if status.is_client_error() {
        "4xx"
    } else if status.is_redirection() {
        "3xx"
    } else {
        "non_success"
    }
}

fn log_outcome(
    provider: Provider,
    operation: &'static str,
    outcome: &'static str,
    status_class: &'static str,
) {
    tracing::info!(
        provider = provider.as_str(),
        operation,
        outcome,
        status_class,
        "ai provider request"
    );
}

fn apply_headers(
    mut builder: reqwest::RequestBuilder,
    headers: Vec<(&'static str, String)>,
) -> Result<reqwest::RequestBuilder, AiError> {
    for (name, value) in headers {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| AiError::ProviderError)?;
        let value = HeaderValue::from_str(&value).map_err(|_| AiError::ProviderError)?;
        builder = builder.header(name, value);
    }
    Ok(builder)
}

async fn read_bounded(mut response: reqwest::Response, cap: usize) -> Result<Vec<u8>, AiError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| AiError::ProviderError)? {
        if body.len().saturating_add(chunk.len()) > cap {
            return Err(AiError::ProviderError);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn validate_target_base(target: &ProviderTarget, transport: Transport) -> Result<String, AiError> {
    normalize_endpoint(target.provider, &target.endpoint_url, transport)
        .map_err(|_| AiError::ProviderError)
}

#[async_trait]
impl ProviderClient for HttpProviderClient {
    async fn list_models(&self, target: &ProviderTarget) -> Result<Vec<String>, AiError> {
        let operation = "list_models";
        let base = match validate_target_base(target, self.transport) {
            Ok(base) => base,
            Err(_) => {
                log_outcome(target.provider, operation, "error", "invalid_endpoint");
                return Err(AiError::ProviderError);
            }
        };
        let url = target.provider.models_url(&base);
        let request = match apply_headers(
            self.client.get(url),
            target.provider.auth_headers(&target.api_key),
        ) {
            Ok(request) => request,
            Err(_) => {
                log_outcome(target.provider, operation, "error", "invalid_request");
                return Err(AiError::ProviderError);
            }
        };
        let response = match request.send().await {
            Ok(response) => response,
            Err(_) => {
                log_outcome(target.provider, operation, "error", "transport");
                return Err(AiError::ProviderError);
            }
        };
        if !response.status().is_success() {
            log_outcome(
                target.provider,
                operation,
                "error",
                status_class(response.status()),
            );
            return Err(AiError::ProviderError);
        }
        let bytes = match read_bounded(response, MAX_MODEL_RESPONSE_BYTES).await {
            Ok(bytes) => bytes,
            Err(_) => {
                log_outcome(
                    target.provider,
                    operation,
                    "error",
                    "oversized_or_transport",
                );
                return Err(AiError::ProviderError);
            }
        };
        let body: serde_json::Value = match serde_json::from_slice(&bytes) {
            Ok(body) => body,
            Err(_) => {
                log_outcome(target.provider, operation, "error", "invalid_response");
                return Err(AiError::ProviderError);
            }
        };
        let models = crate::domain::provider::parse_models_body(&body);
        log_outcome(target.provider, operation, "ok", "2xx");
        Ok(models)
    }

    async fn suggest(
        &self,
        target: &ProviderTarget,
        prompt: &SuggestionPrompt,
    ) -> Result<String, AiError> {
        let operation = "suggest";
        let base = match validate_target_base(target, self.transport) {
            Ok(base) => base,
            Err(_) => {
                log_outcome(target.provider, operation, "error", "invalid_endpoint");
                return Err(AiError::ProviderError);
            }
        };
        let url = target.provider.messages_url(&base);
        let context_prompt = build_context_prompt(&prompt.context_before, &prompt.context_after);
        let body = target.provider.suggestion_body(
            &prompt.model,
            SUGGESTION_SYSTEM_PROMPT,
            &context_prompt,
        );
        let request = match apply_headers(
            self.client.post(url),
            target.provider.auth_headers(&target.api_key),
        ) {
            Ok(request) => request.json(&body),
            Err(_) => {
                log_outcome(target.provider, operation, "error", "invalid_request");
                return Err(AiError::ProviderError);
            }
        };
        let response = match request.send().await {
            Ok(response) => response,
            Err(_) => {
                log_outcome(target.provider, operation, "error", "transport");
                return Err(AiError::ProviderError);
            }
        };
        if !response.status().is_success() {
            log_outcome(
                target.provider,
                operation,
                "error",
                status_class(response.status()),
            );
            return Err(AiError::ProviderError);
        }
        let bytes = match read_bounded(response, MAX_SUGGESTION_RESPONSE_BYTES).await {
            Ok(bytes) => bytes,
            Err(_) => {
                log_outcome(
                    target.provider,
                    operation,
                    "error",
                    "oversized_or_transport",
                );
                return Err(AiError::ProviderError);
            }
        };
        let parsed: serde_json::Value = match serde_json::from_slice(&bytes) {
            Ok(body) => body,
            Err(_) => {
                log_outcome(target.provider, operation, "error", "invalid_response");
                return Err(AiError::ProviderError);
            }
        };
        match target.provider.parse_suggestion_body(&parsed) {
            Some(text) => {
                log_outcome(target.provider, operation, "ok", "2xx");
                Ok(text)
            }
            None => {
                log_outcome(target.provider, operation, "error", "missing_content");
                Err(AiError::ProviderError)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::provider::Provider;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn target(provider: Provider, server: &MockServer, key: &str) -> ProviderTarget {
        ProviderTarget {
            provider,
            endpoint_url: server.uri(),
            api_key: key.to_owned(),
        }
    }

    fn prompt() -> SuggestionPrompt {
        SuggestionPrompt {
            model: "test-model".to_owned(),
            context_before: "Draft body before the cursor".to_owned(),
            context_after: "Draft body after".to_owned(),
        }
    }

    #[tokio::test]
    async fn openai_and_anthropic_requests_use_expected_paths_headers_and_bodies() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [
                    {"id": "gpt-5"},
                    {"id": "gpt-4o"},
                    {"id": "gpt-5"},
                    {"id": "bad id"}
                ]
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "choices": [{"message": {"content": "A continuation sentence."}}]
            })))
            .expect(1)
            .mount(&server)
            .await;

        let client = HttpProviderClient::new(Transport::Loopback).expect("client");
        let openai = target(Provider::OpenAi, &server, "sk-openai-secret");
        let models = client.list_models(&openai).await.expect("models");
        assert_eq!(models, vec!["gpt-4o".to_string(), "gpt-5".to_string()]);
        let suggestion = client.suggest(&openai, &prompt()).await.expect("suggest");
        assert_eq!(suggestion, "A continuation sentence.");

        let requests = server.received_requests().await.expect("requests");
        assert_eq!(requests.len(), 2);
        let list = &requests[0];
        assert_eq!(list.method.as_str(), "GET");
        assert_eq!(
            list.headers
                .get("authorization")
                .and_then(|v| v.to_str().ok()),
            Some("Bearer sk-openai-secret")
        );
        assert!(list.url.query().is_none());
        let suggest = &requests[1];
        assert_eq!(suggest.method.as_str(), "POST");
        let body_text = String::from_utf8_lossy(&suggest.body).into_owned();
        assert!(!body_text.contains("sk-openai-secret"));
        let body: serde_json::Value = serde_json::from_slice(&suggest.body).expect("json");
        assert_eq!(body["model"], "test-model");
        assert_eq!(body["max_tokens"], 80);
        assert_eq!(body["messages"][0]["role"], "system");
        assert!(body["messages"][0]["content"]
            .as_str()
            .expect("system")
            .contains("200"));
        assert!(body["messages"][1]["content"]
            .as_str()
            .expect("context")
            .contains("Draft body before the cursor"));
    }

    #[tokio::test]
    async fn anthropic_requests_use_v1_paths_and_api_key_headers() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "models": [
                    {"id": "claude-b"},
                    {"name": "claude-a"},
                    {"name": "claude-a"},
                    {"name": "bad name"}
                ]
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "content": [
                    {"type": "thinking", "thinking": "ignored"},
                    {"type": "text", "text": "Anthropic sentence."}
                ]
            })))
            .expect(1)
            .mount(&server)
            .await;

        let client = HttpProviderClient::new(Transport::Loopback).expect("client");
        let anthropic = target(Provider::Anthropic, &server, "sk-ant-secret");
        let models = client.list_models(&anthropic).await.expect("models");
        assert_eq!(models, vec!["claude-a".to_string(), "claude-b".to_string()]);
        let suggestion = client
            .suggest(&anthropic, &prompt())
            .await
            .expect("suggest");
        assert_eq!(suggestion, "Anthropic sentence.");

        let requests = server.received_requests().await.expect("requests");
        assert_eq!(requests.len(), 2);
        for request in &requests {
            assert_eq!(
                request
                    .headers
                    .get("x-api-key")
                    .and_then(|v| v.to_str().ok()),
                Some("sk-ant-secret")
            );
            assert_eq!(
                request
                    .headers
                    .get("anthropic-version")
                    .and_then(|v| v.to_str().ok()),
                Some("2023-06-01")
            );
            assert!(request.headers.get("authorization").is_none());
        }
        assert_eq!(
            requests[0].url.query(),
            Some("limit=1000"),
            "Anthropic model list uses the limit query"
        );
        let suggest = &requests[1];
        let body_text = String::from_utf8_lossy(&suggest.body).into_owned();
        assert!(!body_text.contains("sk-ant-secret"));
        let body: serde_json::Value = serde_json::from_slice(&suggest.body).expect("json");
        assert_eq!(body["model"], "test-model");
        assert_eq!(body["max_tokens"], 80);
        assert!(body["system"]
            .as_str()
            .expect("system")
            .contains("one short"));
        assert_eq!(body["messages"][0]["role"], "user");
        assert!(body["messages"][0]["content"]
            .as_str()
            .expect("context")
            .contains("Draft body after"));
    }

    #[tokio::test]
    async fn non_success_responses_are_sanitized_and_not_retried() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(
                ResponseTemplate::new(500).set_body_string("raw upstream body sk-upstream-secret"),
            )
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(
                ResponseTemplate::new(401)
                    .set_body_string("upstream says bad key sk-upstream-secret"),
            )
            .expect(1)
            .mount(&server)
            .await;
        let client = HttpProviderClient::new(Transport::Loopback).expect("client");
        let openai = target(Provider::OpenAi, &server, "sk-provider-key");
        assert_eq!(
            client.list_models(&openai).await,
            Err(AiError::ProviderError)
        );
        assert_eq!(
            client.suggest(&openai, &prompt()).await,
            Err(AiError::ProviderError)
        );
        // `.expect(1)` on both mocks verifies no automatic retry when the server verifies on drop.
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let target_server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{"id": "should-not-be-reached"}]
            })))
            .expect(0)
            .mount(&target_server)
            .await;
        let redirect_server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("{}/v1/models", target_server.uri())),
            )
            .expect(1)
            .mount(&redirect_server)
            .await;
        let client = HttpProviderClient::new(Transport::Loopback).expect("client");
        let openai = target(Provider::OpenAi, &redirect_server, "sk-key");
        assert_eq!(
            client.list_models(&openai).await,
            Err(AiError::ProviderError)
        );
        let requests = target_server.received_requests().await.expect("requests");
        assert!(requests.is_empty(), "redirect target must not be called");
    }

    #[tokio::test]
    async fn oversized_bodies_are_rejected_at_caps() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![
                b'x';
                MAX_MODEL_RESPONSE_BYTES
                    + 1
            ]))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![
                b'x';
                MAX_SUGGESTION_RESPONSE_BYTES
                    + 1
            ]))
            .mount(&server)
            .await;
        let client = HttpProviderClient::new(Transport::Loopback).expect("client");
        let openai = target(Provider::OpenAi, &server, "sk-key");
        assert_eq!(
            client.list_models(&openai).await,
            Err(AiError::ProviderError)
        );
        assert_eq!(
            client.suggest(&openai, &prompt()).await,
            Err(AiError::ProviderError)
        );
    }

    #[tokio::test]
    async fn timeouts_map_to_safe_provider_error() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(Duration::from_millis(500))
                    .set_body_json(serde_json::json!({"data": []})),
            )
            .mount(&server)
            .await;
        let client = HttpProviderClient::with_timeouts(
            Transport::Loopback,
            Duration::from_millis(50),
            Duration::from_millis(100),
        )
        .expect("client");
        let openai = target(Provider::OpenAi, &server, "sk-key");
        assert_eq!(
            client.list_models(&openai).await,
            Err(AiError::ProviderError)
        );
    }

    #[tokio::test]
    async fn invalid_endpoint_or_blocked_host_fails_before_network() {
        let client = HttpProviderClient::new(Transport::Loopback).expect("client");
        let blocked = ProviderTarget {
            provider: Provider::OpenAi,
            endpoint_url: "http://169.254.169.254/latest".to_owned(),
            api_key: "sk-key".to_owned(),
        };
        assert_eq!(
            client.list_models(&blocked).await,
            Err(AiError::ProviderError)
        );
        let proxied = HttpProviderClient::new(Transport::Proxied).expect("client");
        let loopback = ProviderTarget {
            provider: Provider::OpenAi,
            endpoint_url: "http://127.0.0.1:8080/v1".to_owned(),
            api_key: "sk-key".to_owned(),
        };
        assert_eq!(
            proxied.list_models(&loopback).await,
            Err(AiError::ProviderError)
        );
    }

    #[tokio::test]
    async fn resolver_filters_blocked_addresses_and_loopback_by_transport() {
        assert!(resolve_allowed("169.254.169.254", Transport::Loopback)
            .await
            .is_err());
        assert!(resolve_allowed("10.0.0.1", Transport::Proxied)
            .await
            .is_err());
        assert_eq!(
            resolve_allowed("127.0.0.1", Transport::Loopback)
                .await
                .expect("loopback allowed")
                .len(),
            1
        );
        assert!(resolve_allowed("127.0.0.1", Transport::Proxied)
            .await
            .is_err());
        assert!(resolve_allowed("::ffff:127.0.0.1", Transport::Loopback)
            .await
            .is_err());
        let public = resolve_allowed("8.8.8.8", Transport::Proxied)
            .await
            .expect("public allowed");
        assert_eq!(public.len(), 1);
    }

    struct SharedWriter(Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for SharedWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("buffer").extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn logs_never_contain_key_draft_text_or_raw_upstream_body() {
        let buffer = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_writer(move || SharedWriter(writer.clone()))
            .with_ansi(false)
            .without_time()
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        // Re-evaluate the callsite cache: other tests may have hit the same callsites without
        // a subscriber before this scoped one was installed.
        tracing::callsite::rebuild_interest_cache();

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(
                ResponseTemplate::new(500).set_body_string("raw upstream response secret"),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(
                ResponseTemplate::new(500).set_body_string("raw upstream response secret"),
            )
            .mount(&server)
            .await;

        let client = HttpProviderClient::new(Transport::Loopback).expect("client");
        let openai = target(Provider::OpenAi, &server, "sk-log-secret-key");
        let mut draft_prompt = prompt();
        draft_prompt.context_before = "private draft sentence before".to_owned();
        draft_prompt.context_after = "private draft sentence after".to_owned();
        assert_eq!(
            client.list_models(&openai).await,
            Err(AiError::ProviderError)
        );
        assert_eq!(
            client.suggest(&openai, &draft_prompt).await,
            Err(AiError::ProviderError)
        );

        let logs = String::from_utf8(buffer.lock().expect("buffer").clone()).expect("utf8");
        assert!(
            logs.contains("ai provider request"),
            "expected safe log lines: {logs}"
        );
        for secret in [
            "sk-log-secret-key",
            "private draft sentence before",
            "private draft sentence after",
            "raw upstream response secret",
        ] {
            assert!(!logs.contains(secret), "log leaked {secret:?}: {logs}");
        }
    }
}
