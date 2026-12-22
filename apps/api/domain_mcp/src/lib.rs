//! MCP resource domain: CMS-issued credentials and Streamable HTTP
//! (protocol versions 2025-03-26 and 2025-06-18).
//!
//! Mutations stay fail-closed until an approved deployment policy and human
//! security review. Image generation is omitted. GoTrue JWTs are not MCP credentials.

#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]
#![deny(clippy::too_many_lines)]

pub mod api;
pub mod domain;
pub mod handlers;
pub mod infra;
pub mod migrations;
pub mod service;

pub use service::DomainMcpService;

/// Offered to a client that asks for a version this server does not support, or for none.
pub(crate) const LATEST_PROTOCOL_VERSION: &str = "2025-06-18";
pub(crate) const SUPPORTED_PROTOCOL_VERSIONS: [&str; 2] = ["2025-03-26", LATEST_PROTOCOL_VERSION];
pub const CREDENTIAL_TTL_HOURS: i64 = 8;
pub use domain_auth::current_roles::{ADMIN_ROLE as ADMIN, WRITER_ROLE as WRITER};

/// Version reported in `serverInfo.version`: the crate version plus the build commit,
/// e.g. `0.1.1+0123456`, or `0.1.1+unknown` when `MY_CMS_BUILD_SHA` was not set at build time.
pub fn server_version() -> String {
    format!(
        "{}+{}",
        env!("CARGO_PKG_VERSION"),
        short_sha(option_env!("MY_CMS_BUILD_SHA").unwrap_or_default())
    )
}

const SHORT_SHA_LEN: usize = 7;

/// First 7 hex chars of a commit sha; anything shorter or non-hex is `unknown`.
fn short_sha(raw: &str) -> String {
    let short: String = raw.trim().chars().take(SHORT_SHA_LEN).collect();
    if short.chars().count() == SHORT_SHA_LEN && short.chars().all(|c| c.is_ascii_hexdigit()) {
        short
    } else {
        "unknown".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_sha_keeps_first_seven_hex_chars() {
        assert_eq!(short_sha("0123456789abcdef"), "0123456");
    }

    #[test]
    fn short_sha_is_unknown_for_short_empty_or_non_hex_input() {
        for raw in ["", "abc", "012345", "zzzzzzzz", "héllo wörld"] {
            assert_eq!(short_sha(raw), "unknown", "{raw}");
        }
    }

    #[test]
    fn server_version_has_build_suffix() {
        let version = server_version();
        let suffix = version.rsplit('+').next().unwrap();
        assert!(
            suffix == "unknown"
                || (suffix.len() == 7 && suffix.chars().all(|c| c.is_ascii_hexdigit())),
            "{version}"
        );
    }
}
