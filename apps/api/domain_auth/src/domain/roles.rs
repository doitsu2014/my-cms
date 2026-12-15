//! The CMS writer / administrator role names and the one writer-or-admin check (R6).

use crate::infra::role_lookup::CurrentRoleLookup;

/// CMS writer app role.
pub const WRITER_ROLE: &str = "my-headless-cms-writer";
/// CMS administrator app role.
pub const ADMIN_ROLE: &str = "my-headless-cms-administrator";

/// True when `roles` holds the writer or the administrator role.
pub fn has_writer_or_admin(roles: &[String]) -> bool {
    roles.iter().any(|r| r == WRITER_ROLE || r == ADMIN_ROLE)
}

/// Why [`current_roles_if_writer`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleDenied {
    /// No role lookup is configured.
    Unconfigured,
    /// The lookup failed, or the subject holds no writer or administrator role.
    Denied,
}

/// The one writer-or-admin check (R6): current CMS roles for a verified subject.
pub async fn current_roles_if_writer(sub: &str) -> Result<Vec<String>, RoleDenied> {
    writer_roles(CurrentRoleLookup::from_env(), sub).await
}

async fn writer_roles(
    lookup: Option<CurrentRoleLookup>,
    sub: &str,
) -> Result<Vec<String>, RoleDenied> {
    let Some(lookup) = lookup else {
        tracing::warn!(reason = "role_lookup_unconfigured", "current role denied");
        return Err(RoleDenied::Unconfigured);
    };
    let Some(roles) = lookup.roles(sub).await else {
        tracing::warn!(sub = %sub, reason = "role_lookup_denied", "current role denied");
        return Err(RoleDenied::Denied);
    };
    if !has_writer_or_admin(&roles) {
        tracing::warn!(sub = %sub, reason = "role_missing", "current role denied");
        return Err(RoleDenied::Denied);
    }
    Ok(roles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::{ADMIN_ROLE as ADMIN, WRITER_ROLE as WRITER};
    use serde_json::{json, Value};

    #[test]
    fn writer_or_admin_matches_only_cms_roles() {
        assert!(has_writer_or_admin(&[WRITER.to_string()]));
        assert!(has_writer_or_admin(&[ADMIN.to_string()]));
        assert!(!has_writer_or_admin(
            &["my-headless-cms-editor".to_string()]
        ));
        assert!(!has_writer_or_admin(&[]));
    }

    #[tokio::test]
    async fn writer_check_maps_unconfigured_ok_and_denied() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let subject = "5c9c81c9-95d4-45de-8599-613230dc807f";
        assert_eq!(
            writer_roles(None, subject).await,
            Err(RoleDenied::Unconfigured)
        );
        let user = |roles: Value| json!({"id": subject, "app_metadata": {"roles": roles}});
        let server = MockServer::start().await;
        let lookup = || CurrentRoleLookup::new(&server.uri(), "test".into());
        let users = format!("/auth/v1/admin/users/{subject}");
        Mock::given(method("GET"))
            .and(path(users.clone()))
            .respond_with(ResponseTemplate::new(200).set_body_json(user(json!([WRITER]))))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert_eq!(
            writer_roles(lookup(), subject).await,
            Ok(vec![WRITER.to_string()])
        );
        Mock::given(method("GET"))
            .and(path(users.clone()))
            .respond_with(ResponseTemplate::new(200).set_body_json(user(json!([]))))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert_eq!(
            writer_roles(lookup(), subject).await,
            Err(RoleDenied::Denied)
        );
        Mock::given(method("GET"))
            .and(path(users))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        assert_eq!(
            writer_roles(lookup(), subject).await,
            Err(RoleDenied::Denied)
        );
    }
}
