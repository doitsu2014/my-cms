//! `domain_auth` — self-contained Supabase Authentication Service.
//!
//! Owns the CMS authorization server (`api/` adapters, `handlers/` rules,
//! `domain/` values, `infra/` persistence), the GoTrue JWT validation layer
//! (`jwt.rs`), and the `DomainAuthService` composition entry point. The crate depends only on
//! `domain_interface` (plus its own infrastructure dependencies) and
//! SHALL NOT depend on any concrete business domain.
//!
//! Architectural context: `docs/architecture/software-architecture.md`.

#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]

mod api;
pub mod current_roles;
mod domain;
mod handlers;
mod infra;
mod jwt;
pub mod migrations;
pub mod oauth;
pub mod oauth_secrets;
pub mod service;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod testing;

#[cfg(test)]
mod test_lock;

pub use api::cms_token_layer::CmsTokenLayer;
pub use current_roles::{current_roles_if_writer, RoleDenied};
pub use infra::role_lookup::{CurrentIdentity, RoleCache};
pub use handlers::oauth::verify::{verify_access_token, AccessSubject};
pub use jwt::{looks_like_jwt, validate_supabase_token};
pub use jwt::{SupabaseAuthConfig, SupabaseAuthLayer, SupabaseAuthMiddleware};
pub use jwt::{SupabaseClaims, SupabaseToken};
pub use oauth_secrets::{generate_secret, oauth_key_from_env, OAuthSecretKey, OAuthSecretPurpose};
pub use service::DomainAuthService;
