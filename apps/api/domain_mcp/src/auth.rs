use domain_interface::AuthenticatedActor;

pub fn actor_from_lookup(user_id: String, roles: Vec<String>) -> AuthenticatedActor {
    AuthenticatedActor {
        user_id,
        email: None,
        primary_role: "authenticated".to_string(),
        app_roles: roles,
    }
}

/// Reviewed mutation policy: unset/`false` keep writes off; `true` is a valid
/// operator choice after human sign-off. Malformed values fail closed.
pub fn mutation_policy(value: Option<&str>) -> Result<bool, &'static str> {
    match value {
        None | Some("false") => Ok(false),
        Some("true") => Ok(true),
        Some(_) => Err("MCP_MUTATIONS_ENABLED must be false or true"),
    }
}

/// Single request-path env read. Does not infer from Host, `X-Forwarded-*`, or Bearer.
/// Malformed values unwrap to `false` on the request path; startup still rejects them.
pub fn mutations_allowed() -> bool {
    mutation_policy(std::env::var("MCP_MUTATIONS_ENABLED").ok().as_deref()).unwrap_or(false)
}
