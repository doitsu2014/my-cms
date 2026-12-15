//! Compile-only guard (R9, AC2): every `domain_auth` path another crate uses stays reachable.
//! Removing or moving one of these paths fails this file's build.

#![allow(unused_imports)]

use domain_auth::current_roles::{has_writer_or_admin, CurrentRoleLookup, ADMIN_ROLE, WRITER_ROLE};
use domain_auth::oauth::{migrations, OAuthConfig, OAuthConfigError};
use domain_auth::oauth::{ACCESS_TTL_SECS, CODE_TTL_SECS, REFRESH_TTL_SECS, SCOPE_MCP_READ};
use domain_auth::oauth_secrets::{generate_secret, oauth_key_from_env};
use domain_auth::oauth_secrets::{OAuthSecretKey, OAuthSecretPurpose};
use domain_auth::service::DomainAuthService as ServicePath;
use domain_auth::DomainAuthService;
use domain_auth::{current_roles_if_writer, RoleDenied};
use domain_auth::{looks_like_jwt, validate_supabase_token};
use domain_auth::{verify_access_token, AccessSubject};
use domain_auth::{SupabaseAuthConfig, SupabaseAuthLayer, SupabaseClaims, SupabaseToken};

#[test]
fn kept_public_paths_resolve() {
    let _ = (
        SCOPE_MCP_READ,
        CODE_TTL_SECS,
        ACCESS_TTL_SECS,
        REFRESH_TTL_SECS,
    );
    let _ = (ADMIN_ROLE, WRITER_ROLE);
    let _: fn(&[String]) -> bool = has_writer_or_admin;
    let _: fn() -> Option<CurrentRoleLookup> = CurrentRoleLookup::from_env;
    let _: fn() -> Result<OAuthConfig, OAuthConfigError> = OAuthConfig::from_env;
    let _: fn() -> Result<OAuthSecretKey, &'static str> = oauth_key_from_env;
    let _ = generate_secret;
    let _ = OAuthSecretPurpose::AccessToken;
    let _ = migrations::run;
    let _ = DomainAuthService::new;
    let _ = ServicePath::new;
    let _ = SupabaseAuthLayer::new;
    let _: Option<(SupabaseAuthConfig, SupabaseClaims, SupabaseToken)> = None;
    let _ = validate_supabase_token;
    assert!(looks_like_jwt("a.b.c"));
}

#[allow(dead_code)]
async fn facade_signatures(db: &sea_orm::DatabaseConnection, key: &OAuthSecretKey) {
    let _: Option<AccessSubject> = verify_access_token(db, key, "token", "aud", "scope").await;
    let _: Result<Vec<String>, RoleDenied> = current_roles_if_writer("sub").await;
}
