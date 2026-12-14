//! MCP resource domain: CMS-issued credentials and Streamable HTTP (2025-03-26).
//!
//! Mutations stay fail-closed until an approved deployment policy and human
//! security review. Image generation is omitted. GoTrue JWTs are not MCP credentials.

#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod auth;
pub mod credentials;
pub mod migrations;
pub mod oauth_bearer;
pub mod protocol;
pub mod routes;
pub mod service;
pub mod tools;

pub use service::DomainMcpService;

pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
pub const CREDENTIAL_TTL_HOURS: i64 = 8;
pub const WRITER: &str = "my-headless-cms-writer";
pub const ADMIN: &str = "my-headless-cms-administrator";
