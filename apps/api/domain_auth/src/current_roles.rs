//! Server-side role lookup for a previously verified identity, plus the CMS
//! writer / administrator role names shared by the OAuth server and MCP.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;
use uuid::Uuid;

/// CMS writer app role.
pub const WRITER_ROLE: &str = "my-headless-cms-writer";
/// CMS administrator app role.
pub const ADMIN_ROLE: &str = "my-headless-cms-administrator";

/// True when `roles` holds the writer or the administrator role.
pub fn has_writer_or_admin(roles: &[String]) -> bool {
    roles.iter().any(|r| r == WRITER_ROLE || r == ADMIN_ROLE)
}

/// A privileged identity lookup. Its subject must come from a verified token,
/// not from an MCP request or session. No token validation is performed here.
#[derive(Clone)]
pub struct CurrentRoleLookup {
    endpoint: reqwest::Url,
    service_key: String,
    client: reqwest::Client,
}

impl std::fmt::Debug for CurrentRoleLookup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CurrentRoleLookup")
            .field("endpoint", &self.endpoint.as_str())
            .field("service_key", &"[REDACTED]")
            .finish()
    }
}

impl CurrentRoleLookup {
    /// Build the lookup from `SUPABASE_INTERNAL_URL` (or `SUPABASE_URL`) and
    /// `SUPABASE_SERVICE_ROLE_KEY`, read per call on purpose so a role change or
    /// key rotation is picked up without a restart. `None` when either is unset.
    pub fn from_env() -> Option<Self> {
        let url = std::env::var("SUPABASE_INTERNAL_URL")
            .or_else(|_| std::env::var("SUPABASE_URL"))
            .ok()?;
        let key = std::env::var("SUPABASE_SERVICE_ROLE_KEY").ok()?;
        Self::new(&url, key)
    }

    /// Construct a lookup using the trusted Supabase base URL and service key.
    pub fn new(base_url: &str, service_key: String) -> Option<Self> {
        let endpoint = reqwest::Url::parse(&format!(
            "{}/auth/v1/admin/users/",
            base_url.trim_end_matches('/')
        ))
        .ok()?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .ok()?;
        Some(Self {
            endpoint,
            service_key,
            client,
        })
    }

    /// Return currently held CMS roles, or deny on any lookup or data error.
    pub async fn roles(&self, verified_subject: &str) -> Option<Vec<String>> {
        let id = Uuid::parse_str(verified_subject).ok()?;
        if self.service_key.is_empty() {
            return None;
        }
        let url = self.endpoint.join(&id.to_string()).ok()?;
        let response = self
            .client
            .get(url)
            .bearer_auth(&self.service_key)
            .header("apikey", &self.service_key)
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let user: Value = response.json().await.ok()?;
        current_roles(&user, id)
    }
}

fn current_roles(user: &Value, id: Uuid) -> Option<Vec<String>> {
    if Uuid::parse_str(user.get("id")?.as_str()?).ok()? != id {
        return None;
    }
    if !user.get("deleted_at").is_none_or(Value::is_null) {
        return None;
    }
    {
        // GoTrue omits banned_until (omitempty) for users who were never banned.
        match user.get("banned_until").unwrap_or(&Value::Null) {
            Value::Null => {}
            Value::String(value) => {
                if DateTime::parse_from_rfc3339(value)
                    .ok()?
                    .with_timezone(&Utc)
                    > Utc::now()
                {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let roles = user.get("app_metadata")?.get("roles")?.as_array()?;
    let roles: Vec<String> = roles
        .iter()
        .filter_map(Value::as_str)
        .filter(|role| *role == WRITER_ROLE || *role == ADMIN_ROLE)
        .map(str::to_owned)
        .collect();
    if roles.is_empty() {
        None
    } else {
        Some(roles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::{ADMIN_ROLE as ADMIN, WRITER_ROLE as WRITER};
    use serde_json::json;

    #[test]
    fn role_lookup_debug_redacts_key() {
        let lookup =
            CurrentRoleLookup::new("http://127.0.0.1:1", "service-key-secret-value".into())
                .unwrap();
        let shown = format!("{lookup:?}");
        assert!(!shown.contains("service-key-secret-value"));
        assert!(shown.contains("[REDACTED]"));
    }

    #[test]
    fn writer_or_admin_matches_only_cms_roles() {
        assert!(has_writer_or_admin(&[WRITER.to_string()]));
        assert!(has_writer_or_admin(&[ADMIN.to_string()]));
        assert!(!has_writer_or_admin(&["my-headless-cms-editor".to_string()]));
        assert!(!has_writer_or_admin(&[]));
    }

    #[test]
    fn denies_removed_forged_disabled_and_malformed_roles() {
        let id = Uuid::parse_str("5c9c81c9-95d4-45de-8599-613230dc807f").unwrap();
        let mut user = json!({"id": id.to_string(), "banned_until": null,
            "app_metadata": {"roles": [WRITER]}});
        assert_eq!(current_roles(&user, id), Some(vec![WRITER.to_string()]));
        user.as_object_mut().unwrap().remove("banned_until");
        assert_eq!(current_roles(&user, id), Some(vec![WRITER.to_string()]));
        user["banned_until"] = Value::Null;
        user["app_metadata"]["roles"] = json!([]);
        user["user_metadata"] = json!({"roles": [ADMIN]});
        assert_eq!(current_roles(&user, id), None);
        user["app_metadata"]["roles"] = json!([WRITER]);
        user["banned_until"] = json!("2999-01-01T00:00:00Z");
        assert_eq!(current_roles(&user, id), None);
        user["banned_until"] = json!("invalid");
        assert_eq!(current_roles(&user, id), None);
        user["banned_until"] = Value::Null;
        user["deleted_at"] = json!("2025-01-01T00:00:00Z");
        assert_eq!(current_roles(&user, id), None);
        user["deleted_at"] = Value::Null;
        user["id"] = json!("b31bc0f5-d404-4bc1-8b8e-33dd1d71d0af");
        assert_eq!(current_roles(&user, id), None);
    }

    #[tokio::test]
    async fn lookup_reads_current_roles_and_denies_http_failures() {
        use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let app = Router::new().route("/auth/v1/admin/users/{id}", get(
            |State(calls): State<Arc<AtomicUsize>>| async move {
                match calls.fetch_add(1, Ordering::SeqCst) {
                    0 => (StatusCode::OK, Json(json!({"id": "5c9c81c9-95d4-45de-8599-613230dc807f", "banned_until": null, "app_metadata": {"roles": [WRITER]}}))),
                    1 => (StatusCode::OK, Json(json!({"id": "5c9c81c9-95d4-45de-8599-613230dc807f", "banned_until": null, "app_metadata": {"roles": []}}))),
                    _ => (StatusCode::NOT_FOUND, Json(json!({}))),
                }
            })).with_state(calls.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let lookup = CurrentRoleLookup::new(&format!("http://{address}"), "test".into()).unwrap();
        let subject = "5c9c81c9-95d4-45de-8599-613230dc807f";
        assert_eq!(lookup.roles(subject).await, Some(vec![WRITER.to_string()]));
        assert_eq!(lookup.roles(subject).await, None);
        assert_eq!(lookup.roles(subject).await, None);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        server.abort();
    }

    #[tokio::test]
    async fn unavailable_service_and_invalid_subject_deny() {
        let lookup = CurrentRoleLookup::new("http://127.0.0.1:1", "test".into()).unwrap();
        assert_eq!(lookup.roles("not-a-uuid").await, None);
        assert_eq!(
            lookup.roles("5c9c81c9-95d4-45de-8599-613230dc807f").await,
            None
        );
    }
}
