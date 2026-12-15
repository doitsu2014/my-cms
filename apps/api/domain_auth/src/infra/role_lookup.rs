//! Server-side role lookup for a previously verified identity (Supabase Admin API).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde_json::Value;
use uuid::Uuid;

use crate::domain::roles::{RoleDenied, ADMIN_ROLE, WRITER_ROLE};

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
        self.identity(verified_subject).await.map(|i| i.roles)
    }

    /// Current CMS roles and email of the user, or `None` on any lookup or data error,
    /// a ban, a deletion or no CMS role.
    pub async fn identity(&self, verified_subject: &str) -> Option<CurrentIdentity> {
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
        let roles = current_roles(&user, id)?;
        let email = user.get("email").and_then(Value::as_str).map(str::to_owned);
        Some(CurrentIdentity { roles, email })
    }
}

/// What the Admin API says about a user right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentIdentity {
    pub roles: Vec<String>,
    pub email: Option<String>,
}

/// Positive role lookups cached per subject for the admin API (R22).
// ponytail: per-process unbounded map, entries replaced on read after TTL; bounded by active admins; move to an LRU if that ever grows.
#[derive(Debug)]
pub struct RoleCache {
    ttl: Duration,
    map: Mutex<HashMap<String, (Instant, CurrentIdentity)>>,
}

impl RoleCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            map: Mutex::new(HashMap::new()),
        }
    }

    /// The production cache: 30 s, so a role removal or ban applies within 30 s.
    pub fn production() -> Self {
        Self::new(Duration::from_secs(30))
    }

    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    /// A cached identity younger than the TTL, else a live lookup. Only positive results
    /// are cached: a denial or a lookup error re-checks on every request.
    pub async fn get_or_lookup(&self, sub: &str) -> Result<CurrentIdentity, RoleDenied> {
        self.get_or_lookup_with(CurrentRoleLookup::from_env, sub)
            .await
    }

    async fn get_or_lookup_with(
        &self,
        lookup: impl FnOnce() -> Option<CurrentRoleLookup>,
        sub: &str,
    ) -> Result<CurrentIdentity, RoleDenied> {
        if let Some((at, identity)) = self.lock().get(sub) {
            if at.elapsed() < self.ttl {
                return Ok(identity.clone());
            }
        }
        let lookup = lookup().ok_or(RoleDenied::Unconfigured)?;
        let identity = lookup.identity(sub).await.ok_or(RoleDenied::Denied)?;
        self.lock()
            .insert(sub.to_string(), (Instant::now(), identity.clone()));
        Ok(identity)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, (Instant, CurrentIdentity)>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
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
    use crate::domain::roles::{ADMIN_ROLE as ADMIN, WRITER_ROLE as WRITER};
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

    async fn roles_server(roles: Value) -> wiremock::MockServer {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "5c9c81c9-95d4-45de-8599-613230dc807f",
                "email": "a@example.com",
                "app_metadata": {"roles": roles}
            })))
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn identity_carries_roles_and_email() {
        let server = roles_server(json!([ADMIN])).await;
        let lookup = CurrentRoleLookup::new(&server.uri(), "k".into()).unwrap();
        let identity = lookup
            .identity("5c9c81c9-95d4-45de-8599-613230dc807f")
            .await
            .unwrap();
        assert_eq!(identity.roles, vec![ADMIN.to_string()]);
        assert_eq!(identity.email.as_deref(), Some("a@example.com"));
    }

    #[tokio::test]
    async fn role_cache_serves_hits_within_ttl_and_never_caches_denials() {
        let sub = "5c9c81c9-95d4-45de-8599-613230dc807f";
        let admin = roles_server(json!([ADMIN])).await;
        let empty = roles_server(json!([])).await;
        let as_admin = || CurrentRoleLookup::new(&admin.uri(), "k".into());
        let as_nobody = || CurrentRoleLookup::new(&empty.uri(), "k".into());
        let cache = RoleCache::new(Duration::from_millis(200));
        assert!(cache.get_or_lookup_with(as_admin, sub).await.is_ok());
        assert!(
            cache.get_or_lookup_with(as_nobody, sub).await.is_ok(),
            "served from the cache while the answer changed"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            cache.get_or_lookup_with(as_nobody, sub).await,
            Err(RoleDenied::Denied),
            "re-checked after the TTL"
        );
        assert!(
            cache.get_or_lookup_with(as_admin, sub).await.is_ok(),
            "a denial is not cached"
        );
        let unconfigured = RoleCache::new(Duration::from_secs(60));
        assert_eq!(
            unconfigured.get_or_lookup_with(|| None, sub).await,
            Err(RoleDenied::Unconfigured)
        );
    }

    #[test]
    fn production_cache_ttl_is_thirty_seconds() {
        assert_eq!(RoleCache::production().ttl(), Duration::from_secs(30));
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
