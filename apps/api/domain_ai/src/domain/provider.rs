//! Provider protocol rules, endpoint validation/normalization and SSRF address policy.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};
use url::{Host, Url};

use crate::domain::suggestion::{MAX_CONTEXT_AFTER_CHARS, MAX_CONTEXT_BEFORE_CHARS};

pub const MAX_ENDPOINT_URL_LEN: usize = 2048;
/// One bound for model identifiers everywhere (validation, persistence and discovery).
pub const MAX_MODEL_ID_LEN: usize = 128;
pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const MAX_OUTPUT_TOKENS: u32 = 80;

pub const SUGGESTION_SYSTEM_PROMPT: &str = "You continue the article body at the cursor. Reply with exactly one short plain-text sentence of at most 200 characters that fits the surrounding text. Do not use Markdown, code fences, quotes, lists or explanations.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    OpenAi,
    Anthropic,
}

impl Provider {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "openai" => Some(Self::OpenAi),
            "anthropic" => Some(Self::Anthropic),
            _ => None,
        }
    }

    pub const fn default_endpoint(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com",
        }
    }

    /// Model-list URL for a normalized base endpoint.
    pub fn models_url(self, normalized_base: &str) -> String {
        match self {
            Self::OpenAi => format!("{normalized_base}/models"),
            Self::Anthropic => format!("{normalized_base}/v1/models?limit=1000"),
        }
    }

    /// Suggestion URL for a normalized base endpoint.
    pub fn messages_url(self, normalized_base: &str) -> String {
        match self {
            Self::OpenAi => format!("{normalized_base}/chat/completions"),
            Self::Anthropic => format!("{normalized_base}/v1/messages"),
        }
    }

    /// Authentication headers. The key appears only here, never in URLs or bodies.
    pub fn auth_headers(self, api_key: &str) -> Vec<(&'static str, String)> {
        match self {
            Self::OpenAi => vec![("Authorization", format!("Bearer {api_key}"))],
            Self::Anthropic => vec![
                ("x-api-key", api_key.to_owned()),
                ("anthropic-version", ANTHROPIC_VERSION.to_owned()),
            ],
        }
    }

    /// Request body for one suggestion continuation.
    pub fn suggestion_body(
        self,
        model: &str,
        system_prompt: &str,
        context_prompt: &str,
    ) -> serde_json::Value {
        match self {
            Self::OpenAi => serde_json::json!({
                "model": model,
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": context_prompt}
                ],
                "max_tokens": MAX_OUTPUT_TOKENS,
            }),
            Self::Anthropic => serde_json::json!({
                "model": model,
                "max_tokens": MAX_OUTPUT_TOKENS,
                "system": system_prompt,
                "messages": [
                    {"role": "user", "content": context_prompt}
                ],
            }),
        }
    }

    /// Extracts the suggestion text from a provider response body.
    pub fn parse_suggestion_body(self, body: &serde_json::Value) -> Option<String> {
        match self {
            Self::OpenAi => body
                .get("choices")?
                .as_array()?
                .first()?
                .get("message")?
                .get("content")?
                .as_str()
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned),
            Self::Anthropic => {
                let blocks = body.get("content")?.as_array()?;
                let text: Vec<&str> = blocks
                    .iter()
                    .filter(|block| block.get("type").and_then(|v| v.as_str()) == Some("text"))
                    .filter_map(|block| block.get("text").and_then(|v| v.as_str()))
                    .filter(|text| !text.trim().is_empty())
                    .collect();
                if text.is_empty() {
                    None
                } else {
                    Some(text.join(" "))
                }
            }
        }
    }
}

/// How the gateway is bound: `Loopback` allows local HTTP endpoints, `Proxied` requires HTTPS
/// and public addresses only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Loopback,
    Proxied,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndpointError {
    #[error("endpoint URL must be between 1 and 2048 characters")]
    InvalidLength,
    #[error("endpoint URL must not contain whitespace or control characters")]
    ContainsWhitespace,
    #[error("endpoint URL is not a valid URL")]
    InvalidUrl,
    #[error("endpoint URL must not include credentials, query or fragment")]
    DisallowedComponents,
    #[error("endpoint URL must use http or https")]
    UnsupportedScheme,
    #[error("proxied deployments require an https endpoint URL")]
    HttpsRequired,
    #[error("http endpoint URLs are only allowed for loopback addresses")]
    LoopbackHttpOnly,
    #[error("endpoint URL targets a blocked or private address")]
    BlockedAddress,
}

fn is_loopback_name(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "localhost" || host.ends_with(".localhost")
}

fn is_loopback_bind(host: &str) -> bool {
    host.parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// Derives the transport policy from the bind host the same way the backup domain does.
pub fn transport_from_bind_host(bind_host: &str) -> Transport {
    if is_loopback_bind(bind_host) {
        Transport::Loopback
    } else {
        Transport::Proxied
    }
}

/// Whether an address must be refused by the provider client. Loopback is allowed only when
/// `allow_loopback` is set (local development/tests on a loopback bind).
pub fn is_blocked_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4, allow_loopback),
        IpAddr::V6(v6) => is_blocked_v6(v6, allow_loopback),
    }
}

fn is_blocked_v4(ip: Ipv4Addr, allow_loopback: bool) -> bool {
    let octets = ip.octets();
    let first = octets[0];
    let second = octets[1];
    let is_loopback = first == 127;
    if is_loopback {
        return !allow_loopback;
    }
    let is_private = first == 10
        || (first == 172 && (16..=31).contains(&second))
        || (first == 192 && second == 168)
        || (first == 100 && (64..=127).contains(&second));
    let is_link_local = first == 169 && second == 254;
    let is_multicast = (224..=239).contains(&first);
    let is_unspecified = first == 0;
    let is_broadcast = ip == Ipv4Addr::BROADCAST;
    let third = octets[2];
    let is_reserved = first >= 240
        || (first == 192 && second == 0 && (third == 0 || third == 2))
        || (first == 198 && (second == 18 || second == 19))
        || (first == 198 && second == 51 && third == 100)
        || (first == 203 && second == 0 && third == 113);
    is_private || is_link_local || is_multicast || is_unspecified || is_broadcast || is_reserved
}

fn is_blocked_v6(ip: Ipv6Addr, allow_loopback: bool) -> bool {
    // IPv4-mapped and IPv4-compatible forms are always blocked: they are a common SSRF bypass.
    if ip.to_ipv4_mapped().is_some() {
        return true;
    }
    let segments = ip.segments();
    if ip.is_loopback() {
        return !allow_loopback;
    }
    if ip.is_unspecified() || ip.is_multicast() {
        return true;
    }
    let is_unique_local = (segments[0] & 0xfe00) == 0xfc00;
    let is_link_local = (segments[0] & 0xffc0) == 0xfe80;
    let is_site_local = (segments[0] & 0xffc0) == 0xfec0;
    let is_documentation = segments[0] == 0x2001 && segments[1] == 0x0db8;
    let is_ipv4_compatible = segments[0..6] == [0, 0, 0, 0, 0, 0];
    is_unique_local || is_link_local || is_site_local || is_documentation || is_ipv4_compatible
}

fn literal_host_blocked(
    host: &Host<&str>,
    transport: Transport,
    scheme_is_http: bool,
) -> Result<(), EndpointError> {
    match host {
        Host::Ipv4(ip) => {
            if transport == Transport::Proxied && ip.is_loopback() {
                return Err(EndpointError::BlockedAddress);
            }
            if is_blocked_v4(*ip, transport == Transport::Loopback) {
                return Err(EndpointError::BlockedAddress);
            }
            if scheme_is_http && transport == Transport::Loopback && !ip.is_loopback() {
                return Err(EndpointError::LoopbackHttpOnly);
            }
            Ok(())
        }
        Host::Ipv6(ip) => {
            if transport == Transport::Proxied && ip.is_loopback() {
                return Err(EndpointError::BlockedAddress);
            }
            if is_blocked_v6(*ip, transport == Transport::Loopback) {
                return Err(EndpointError::BlockedAddress);
            }
            if scheme_is_http && transport == Transport::Loopback && !ip.is_loopback() {
                return Err(EndpointError::LoopbackHttpOnly);
            }
            Ok(())
        }
        Host::Domain(domain) => {
            if is_loopback_name(domain) {
                if transport == Transport::Proxied {
                    return Err(EndpointError::BlockedAddress);
                }
                return Ok(());
            }
            if scheme_is_http && transport == Transport::Loopback {
                return Err(EndpointError::LoopbackHttpOnly);
            }
            Ok(())
        }
    }
}

fn openai_base_path(path: &str) -> String {
    let mut path = path.trim_end_matches('/').to_owned();
    // Collapse repeated trailing `/v1` segments so defaults never become `/v1/v1`.
    loop {
        if let Some(before) = path.strip_suffix("/v1") {
            if before.ends_with("/v1") {
                path = before.to_owned();
                continue;
            }
        }
        break;
    }
    if path.ends_with("/v1") {
        path
    } else if path.is_empty() {
        "/v1".to_owned()
    } else {
        format!("{path}/v1")
    }
}

fn anthropic_base_path(path: &str) -> String {
    let mut path = path.trim_end_matches('/').to_owned();
    while let Some(before) = path.strip_suffix("/v1") {
        path = before.to_owned();
    }
    path
}

fn format_origin(url: &Url) -> String {
    let scheme = url.scheme();
    let host = match url.host() {
        Some(Host::Domain(domain)) => domain.to_owned(),
        Some(Host::Ipv4(ip)) => ip.to_string(),
        Some(Host::Ipv6(ip)) => format!("[{ip}]"),
        None => String::new(),
    };
    match url.port() {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    }
}

/// Validates an endpoint URL for the provider and transport and returns its normalized base.
///
/// OpenAI bases always end in exactly one `/v1`; Anthropic bases never end in `/v1`.
pub fn normalize_endpoint(
    provider: Provider,
    raw: &str,
    transport: Transport,
) -> Result<String, EndpointError> {
    if raw.is_empty() || raw.len() > MAX_ENDPOINT_URL_LEN {
        return Err(EndpointError::InvalidLength);
    }
    if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(EndpointError::ContainsWhitespace);
    }
    let url = Url::parse(raw).map_err(|_| EndpointError::InvalidUrl)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(EndpointError::DisallowedComponents);
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(EndpointError::DisallowedComponents);
    }
    let scheme = url.scheme();
    let scheme_is_http = match scheme {
        "https" => false,
        "http" => true,
        _ => return Err(EndpointError::UnsupportedScheme),
    };
    let Some(host) = url.host() else {
        return Err(EndpointError::InvalidUrl);
    };
    if scheme_is_http && transport == Transport::Proxied {
        return Err(EndpointError::HttpsRequired);
    }
    literal_host_blocked(&host, transport, scheme_is_http)?;
    let path = match provider {
        Provider::OpenAi => openai_base_path(url.path()),
        Provider::Anthropic => anthropic_base_path(url.path()),
    };
    let origin = format_origin(&url);
    let normalized = if path.is_empty() || path == "/" {
        origin
    } else {
        format!("{origin}{path}")
    };
    if normalized.len() > MAX_ENDPOINT_URL_LEN {
        return Err(EndpointError::InvalidLength);
    }
    Ok(normalized)
}

/// Model identifier rule shared by saved models and discovered model lists.
pub fn is_valid_model_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_MODEL_ID_LEN
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'/' | b'@' | b'-')
        })
}

/// Parses model identifiers from either `data[].id` or `models[].id`/`name`, filtering invalid
/// identifiers and returning them sorted and deduplicated.
pub fn parse_models_body(body: &serde_json::Value) -> Vec<String> {
    let mut models: Vec<String> = ["data", "models"]
        .iter()
        .filter_map(|key| body.get(*key).and_then(serde_json::Value::as_array))
        .flatten()
        .filter_map(|entry| {
            entry
                .get("id")
                .and_then(serde_json::Value::as_str)
                .or_else(|| entry.get("name").and_then(serde_json::Value::as_str))
        })
        .filter(|id| is_valid_model_id(id))
        .map(str::to_owned)
        .collect();
    models.sort();
    models.dedup();
    models
}

fn cap_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

/// Builds the user prompt from only the capped body context around the cursor.
pub fn build_context_prompt(context_before: &str, context_after: &str) -> String {
    let before = cap_chars(context_before, MAX_CONTEXT_BEFORE_CHARS);
    let after = cap_chars(context_after, MAX_CONTEXT_AFTER_CHARS);
    format!("Text before the cursor:\n{before}\n\nText after the cursor:\n{after}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn openai_urls_normalize_with_and_without_v1() {
        for (raw, expected) in [
            ("https://api.openai.com/v1", "https://api.openai.com/v1"),
            ("https://api.openai.com/v1/", "https://api.openai.com/v1"),
            ("https://api.openai.com/v1/v1", "https://api.openai.com/v1"),
            ("https://api.openai.com", "https://api.openai.com/v1"),
            (
                "https://gateway.example/openai",
                "https://gateway.example/openai/v1",
            ),
            (
                "https://gateway.example/openai/v1",
                "https://gateway.example/openai/v1",
            ),
        ] {
            assert_eq!(
                normalize_endpoint(Provider::OpenAi, raw, Transport::Proxied).unwrap(),
                expected,
                "{raw}"
            );
        }
        let base = normalize_endpoint(
            Provider::OpenAi,
            "https://api.openai.com/v1",
            Transport::Proxied,
        )
        .unwrap();
        assert_eq!(base, Provider::OpenAi.default_endpoint());
        assert_eq!(
            Provider::OpenAi.models_url(&base),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(
            Provider::OpenAi.messages_url(&base),
            "https://api.openai.com/v1/chat/completions"
        );
    }

    #[test]
    fn anthropic_urls_strip_trailing_v1() {
        for (raw, expected) in [
            ("https://api.anthropic.com", "https://api.anthropic.com"),
            ("https://api.anthropic.com/", "https://api.anthropic.com"),
            ("https://api.anthropic.com/v1", "https://api.anthropic.com"),
            (
                "https://gateway.example/anthropic/v1",
                "https://gateway.example/anthropic",
            ),
        ] {
            assert_eq!(
                normalize_endpoint(Provider::Anthropic, raw, Transport::Proxied).unwrap(),
                expected,
                "{raw}"
            );
        }
        let base = normalize_endpoint(
            Provider::Anthropic,
            "https://api.anthropic.com",
            Transport::Proxied,
        )
        .unwrap();
        assert_eq!(base, Provider::Anthropic.default_endpoint());
        assert_eq!(
            Provider::Anthropic.models_url(&base),
            "https://api.anthropic.com/v1/models?limit=1000"
        );
        assert_eq!(
            Provider::Anthropic.messages_url(&base),
            "https://api.anthropic.com/v1/messages"
        );
    }

    #[test]
    fn request_headers_and_bodies_match_provider_protocol() {
        let openai_headers = Provider::OpenAi.auth_headers("sk-secret");
        assert_eq!(
            openai_headers,
            vec![("Authorization", "Bearer sk-secret".to_string())]
        );
        let anthropic_headers = Provider::Anthropic.auth_headers("sk-secret");
        assert_eq!(
            anthropic_headers,
            vec![
                ("x-api-key", "sk-secret".to_string()),
                ("anthropic-version", "2023-06-01".to_string()),
            ]
        );

        let openai = Provider::OpenAi.suggestion_body("gpt-test", "sys", "ctx");
        assert_eq!(openai["model"], "gpt-test");
        assert_eq!(openai["max_tokens"], 80);
        assert_eq!(openai["messages"][0]["role"], "system");
        assert_eq!(openai["messages"][0]["content"], "sys");
        assert_eq!(openai["messages"][1]["role"], "user");
        assert_eq!(openai["messages"][1]["content"], "ctx");
        assert!(!openai.to_string().contains("sk-secret"));

        let anthropic = Provider::Anthropic.suggestion_body("claude-test", "sys", "ctx");
        assert_eq!(anthropic["model"], "claude-test");
        assert_eq!(anthropic["max_tokens"], 80);
        assert_eq!(anthropic["system"], "sys");
        assert_eq!(anthropic["messages"][0]["role"], "user");
        assert_eq!(anthropic["messages"][0]["content"], "ctx");
        assert!(!anthropic.to_string().contains("sk-secret"));
    }

    #[test]
    fn suggestion_body_parses_openai_and_anthropic_responses() {
        let openai = json!({"choices": [{"message": {"content": "Hello world."}}]});
        assert_eq!(
            Provider::OpenAi.parse_suggestion_body(&openai),
            Some("Hello world.".to_string())
        );
        assert_eq!(
            Provider::OpenAi.parse_suggestion_body(&json!({"choices": []})),
            None
        );
        assert_eq!(
            Provider::OpenAi
                .parse_suggestion_body(&json!({"choices": [{"message": {"content": "  "}}]})),
            None
        );
        let anthropic = json!({"content": [{"type": "thinking", "thinking": "x"}, {"type": "text", "text": "Hello world."}]});
        assert_eq!(
            Provider::Anthropic.parse_suggestion_body(&anthropic),
            Some("Hello world.".to_string())
        );
        assert_eq!(
            Provider::Anthropic
                .parse_suggestion_body(&json!({"content": [{"type": "text", "text": 5}]})),
            None
        );
    }

    #[test]
    fn model_list_parses_both_shapes_filtering_sorting_and_deduping() {
        let body = json!({
            "data": [
                {"id": "gpt-5"},
                {"id": "claude-opus-5-5"},
                {"id": "bad id"},
                {"id": ""},
                {"id": "gpt-5"}
            ]
        });
        assert_eq!(
            parse_models_body(&body),
            vec!["claude-opus-5-5".to_string(), "gpt-5".to_string()]
        );
        let body = json!({
            "models": [
                {"name": "qwen3:32b"},
                {"id": "models/gemini-2.5"},
                {"name": "qwen3:32b"},
                {"name": "bad*name"}
            ]
        });
        assert_eq!(
            parse_models_body(&body),
            vec!["models/gemini-2.5".to_string(), "qwen3:32b".to_string()]
        );
        assert!(parse_models_body(&json!({"object": "list"})).is_empty());
    }

    #[test]
    fn model_identifier_validation_matches_one_bound() {
        assert!(is_valid_model_id("gpt-5.2-mini"));
        assert!(is_valid_model_id("claude-sonnet-4-5@2025"));
        assert!(is_valid_model_id("models/gemini_2:preview"));
        assert!(!is_valid_model_id(""));
        assert!(!is_valid_model_id("has space"));
        assert!(!is_valid_model_id(&"a".repeat(MAX_MODEL_ID_LEN + 1)));
        assert!(is_valid_model_id(&"a".repeat(MAX_MODEL_ID_LEN)));
    }

    #[test]
    fn endpoint_validation_rejects_malformed_and_disallowed_urls() {
        let cases = [
            ("", EndpointError::InvalidLength),
            (
                "https://api.openai.com/v1?x=1",
                EndpointError::DisallowedComponents,
            ),
            (
                "https://api.openai.com/v1#frag",
                EndpointError::DisallowedComponents,
            ),
            (
                "https://user:pass@api.openai.com/v1",
                EndpointError::DisallowedComponents,
            ),
            (
                "https://api.openai.com/v1 with space",
                EndpointError::ContainsWhitespace,
            ),
            ("ftp://api.openai.com/v1", EndpointError::UnsupportedScheme),
            ("not a url", EndpointError::ContainsWhitespace),
        ];
        for (raw, expected) in cases {
            assert_eq!(
                normalize_endpoint(Provider::OpenAi, raw, Transport::Proxied),
                Err(expected),
                "{raw}"
            );
        }
        assert_eq!(
            normalize_endpoint(
                Provider::OpenAi,
                &format!("https://api.openai.com/{}", "a".repeat(2040)),
                Transport::Proxied
            ),
            Err(EndpointError::InvalidLength)
        );
    }

    #[test]
    fn transport_policy_blocks_private_and_metadata_targets() {
        for raw in [
            "http://10.0.0.1",
            "https://10.0.0.1",
            "https://192.168.1.10/v1",
            "https://172.16.0.1/v1",
            "https://169.254.169.254/latest",
            "https://100.64.0.1",
            "https://[fc00::1]",
            "https://[fe80::1]",
            "https://[::ffff:127.0.0.1]",
            "https://[::ffff:169.254.169.254]",
            "https://224.0.0.1",
            "https://0.0.0.0",
            "https://255.255.255.255",
        ] {
            assert!(
                normalize_endpoint(Provider::OpenAi, raw, Transport::Loopback).is_err(),
                "loopback transport blocks {raw}"
            );
            assert!(
                normalize_endpoint(Provider::OpenAi, raw, Transport::Proxied).is_err(),
                "proxied transport blocks {raw}"
            );
        }
        for raw in [
            "http://127.0.0.1:8080/v1",
            "http://127.1.2.3:9000",
            "http://[::1]:8080/v1",
            "http://localhost:8080/v1",
        ] {
            assert!(
                normalize_endpoint(Provider::OpenAi, raw, Transport::Loopback).is_ok(),
                "loopback transport allows {raw}"
            );
            assert_eq!(
                normalize_endpoint(Provider::OpenAi, raw, Transport::Proxied),
                Err(EndpointError::HttpsRequired),
                "proxied rejects http {raw}"
            );
        }
        assert_eq!(
            normalize_endpoint(Provider::OpenAi, "https://127.0.0.1/v1", Transport::Proxied),
            Err(EndpointError::BlockedAddress)
        );
        assert_eq!(
            normalize_endpoint(Provider::OpenAi, "http://example.com", Transport::Loopback),
            Err(EndpointError::LoopbackHttpOnly)
        );
        assert!(normalize_endpoint(
            Provider::OpenAi,
            "https://api.openai.com/v1",
            Transport::Proxied
        )
        .is_ok());
    }

    #[test]
    fn ip_policy_covers_ipv4_and_ipv6_ranges() {
        for ip in [
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "224.0.0.1",
            "239.255.255.255",
            "0.0.0.0",
            "255.255.255.255",
            "240.0.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            "::",
            "::ffff:192.168.1.1",
            "::ffff:169.254.169.254",
        ] {
            let parsed: IpAddr = ip.parse().unwrap();
            assert!(is_blocked_ip(parsed, true), "{ip} must be blocked");
            assert!(is_blocked_ip(parsed, false), "{ip} must be blocked");
        }
        for ip in ["127.0.0.1", "127.9.9.9", "::1"] {
            let parsed: IpAddr = ip.parse().unwrap();
            assert!(!is_blocked_ip(parsed, true), "{ip} loopback allowed");
            assert!(is_blocked_ip(parsed, false), "{ip} loopback blocked");
        }
        for ip in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111"] {
            let parsed: IpAddr = ip.parse().unwrap();
            assert!(!is_blocked_ip(parsed, true), "{ip} public");
            assert!(!is_blocked_ip(parsed, false), "{ip} public");
        }
    }

    #[test]
    fn context_prompt_contains_only_capped_context() {
        let long_before = "a".repeat(MAX_CONTEXT_BEFORE_CHARS + 50);
        let long_after = "b".repeat(MAX_CONTEXT_AFTER_CHARS + 50);
        let prompt = build_context_prompt(&long_before, &long_after);
        assert!(!prompt.contains(&"a".repeat(MAX_CONTEXT_BEFORE_CHARS + 1)));
        assert!(!prompt.contains(&"b".repeat(MAX_CONTEXT_AFTER_CHARS + 1)));
        assert!(prompt.contains(&"a".repeat(MAX_CONTEXT_BEFORE_CHARS)));
        assert!(prompt.contains(&"b".repeat(MAX_CONTEXT_AFTER_CHARS)));
        assert!(SUGGESTION_SYSTEM_PROMPT.contains("200"));
        assert!(SUGGESTION_SYSTEM_PROMPT
            .to_lowercase()
            .contains("one short"));
    }

    #[test]
    fn transport_follows_bind_host_like_backup() {
        assert_eq!(transport_from_bind_host("127.0.0.1"), Transport::Loopback);
        assert_eq!(transport_from_bind_host("::1"), Transport::Loopback);
        assert_eq!(transport_from_bind_host("0.0.0.0"), Transport::Proxied);
        assert_eq!(transport_from_bind_host(""), Transport::Proxied);
    }
}
