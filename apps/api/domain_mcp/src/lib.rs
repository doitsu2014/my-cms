//! MCP resource domain: CMS-issued credentials and Streamable HTTP (2025-03-26).
//!
//! Mutations stay fail-closed until an approved deployment policy and human
//! security review. Image generation is omitted. GoTrue JWTs are not MCP credentials.

#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]
#![deny(clippy::too_many_lines)]

pub mod auth;
pub mod config;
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
pub use domain_auth::current_roles::{ADMIN_ROLE as ADMIN, WRITER_ROLE as WRITER};
