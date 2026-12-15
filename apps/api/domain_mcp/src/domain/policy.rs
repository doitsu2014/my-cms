use domain_interface::AuthenticatedActor;

pub fn actor_from_lookup(user_id: String, roles: Vec<String>) -> AuthenticatedActor {
    AuthenticatedActor {
        user_id,
        email: None,
        primary_role: "authenticated".to_string(),
        app_roles: roles,
    }
}

/// The one mutation-flag definition lives in `domain_auth` (D4).
pub use domain_auth::oauth::mutation_policy;
