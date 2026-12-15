use domain_interface::AuthenticatedActor;

pub fn actor_from_lookup(user_id: String, roles: Vec<String>) -> AuthenticatedActor {
    AuthenticatedActor {
        user_id,
        email: None,
        primary_role: "authenticated".to_string(),
        app_roles: roles,
    }
}

/// No deployment policy for enabling mutations has been approved yet.
pub fn mutation_policy(value: Option<&str>) -> Result<bool, &'static str> {
    match value {
        None | Some("false") => Ok(false),
        Some("true") => Err("MCP mutations cannot be enabled before security review"),
        Some(_) => Err("MCP_MUTATIONS_ENABLED must be false"),
    }
}

/// Always `false` until a reviewed policy exists. The only request-path env read of
/// this crate (R5 exception 2), kept so the flag can never enable mutations at runtime.
pub fn mutations_allowed() -> bool {
    mutation_policy(std::env::var("MCP_MUTATIONS_ENABLED").ok().as_deref()).unwrap_or(false)
}
