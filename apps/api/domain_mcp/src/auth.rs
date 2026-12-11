use domain_auth::current_roles::CurrentRoleLookup;
use domain_interface::AuthenticatedActor;

use crate::{ADMIN, WRITER};

pub fn has_writer_or_admin(roles: &[String]) -> bool {
    roles.iter().any(|r| r == WRITER || r == ADMIN)
}

pub fn actor_from_lookup(user_id: String, roles: Vec<String>) -> AuthenticatedActor {
    AuthenticatedActor {
        user_id,
        email: None,
        primary_role: "authenticated".to_string(),
        app_roles: roles,
    }
}

pub fn lookup_from_env() -> Option<CurrentRoleLookup> {
    let url = std::env::var("SUPABASE_INTERNAL_URL")
        .or_else(|_| std::env::var("SUPABASE_URL"))
        .ok()?;
    let key = std::env::var("SUPABASE_SERVICE_ROLE_KEY").ok()?;
    CurrentRoleLookup::new(&url, key)
}

pub fn mcp_audience() -> String {
    std::env::var("MCP_RESOURCE_URL").unwrap_or_else(|_| "http://127.0.0.1:8989/mcp".to_string())
}

/// No deployment policy for enabling mutations has been approved yet.
pub fn mutation_policy(value: Option<&str>) -> Result<bool, &'static str> {
    match value {
        None | Some("false") => Ok(false),
        Some("true") => Err("MCP mutations cannot be enabled before security review"),
        Some(_) => Err("MCP_MUTATIONS_ENABLED must be false"),
    }
}

pub fn mutations_allowed() -> bool {
    match std::env::var("MCP_MUTATIONS_ENABLED") {
        Ok(value) => mutation_policy(Some(&value)).unwrap_or(false),
        Err(std::env::VarError::NotPresent) => false,
        Err(_) => false,
    }
}
