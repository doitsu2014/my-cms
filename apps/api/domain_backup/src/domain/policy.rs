//! Administrator and resource authorization rules (FN-03, FN-04; TS-04, TS-05b, TS-59).

use axum::http::{header, HeaderMap, StatusCode};
use domain_interface::AuthenticatedActor;
use thiserror::Error;
use uuid::Uuid;

use super::config::Transport;
use super::instance::InstanceRegistry;
use crate::ports::policy::{ClaimPolicy, PolicyDecision, PolicyError};

pub const ADMIN_ROLE: &str = "my-headless-cms-administrator";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorizationFailure {
    RoleRequired,
    HostNotAllowed,
    /// Proxied transport without `X-Forwarded-Proto: https` (R1).
    TlsRequired,
    OriginNotAllowed,
}

impl AuthorizationFailure {
    pub fn status(self) -> StatusCode {
        match self {
            Self::RoleRequired
            | Self::HostNotAllowed
            | Self::TlsRequired
            | Self::OriginNotAllowed => StatusCode::FORBIDDEN,
        }
    }

    pub fn reason_code(self) -> &'static str {
        match self {
            Self::RoleRequired => "ROLE_REQUIRED",
            Self::HostNotAllowed => "HOST_NOT_ALLOWED",
            Self::TlsRequired => "TLS_REQUIRED",
            Self::OriginNotAllowed => "ORIGIN_NOT_ALLOWED",
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
#[error("configured instance does not match the job")]
pub struct ResourceDenied;

/// Order: role, Host, TLS marker (proxied only), Origin. The auth layer's 401 runs before
/// this. `Loopback` accepts the loopback names with the configured port; `Proxied` accepts the
/// `BACKUP_ALLOWED_HOSTS` allowlist and requires `X-Forwarded-Proto: https` from the trusted
/// proxy (R1).
pub fn authorize_operation(
    actor: Option<&AuthenticatedActor>,
    headers: &HeaderMap,
    require_origin: bool,
    transport: Transport,
    configured_port: u16,
    allowed_hosts: &[String],
    allowed_origins: &[String],
) -> Result<(), AuthorizationFailure> {
    let Some(actor) = actor else {
        return Err(AuthorizationFailure::RoleRequired);
    };
    if !actor.has_any_role(&[ADMIN_ROLE]) {
        return Err(AuthorizationFailure::RoleRequired);
    }
    let host_ok = match transport {
        Transport::Loopback => loopback_host_allowed(headers, configured_port),
        Transport::Proxied => allowlisted_host_allowed(headers, allowed_hosts),
    };
    if !host_ok {
        return Err(AuthorizationFailure::HostNotAllowed);
    }
    if transport == Transport::Proxied && !forwarded_https(headers) {
        return Err(AuthorizationFailure::TlsRequired);
    }
    if require_origin && !origin_allowed(headers, allowed_origins) {
        return Err(AuthorizationFailure::OriginNotAllowed);
    }
    Ok(())
}

/// Exactly one value, exactly `https`: a list such as `https, http` is not the proxy's marker.
pub fn forwarded_https(headers: &HeaderMap) -> bool {
    let mut values = headers.get_all("x-forwarded-proto").iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value
            .to_str()
            .is_ok_and(|v| v.trim().eq_ignore_ascii_case("https")),
        _ => false,
    }
}

/// An allowlist entry `name` matches any port; `name:port` matches that port only.
pub fn allowlisted_host_allowed(headers: &HeaderMap, allowed_hosts: &[String]) -> bool {
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    let name = host.split_once(':').map_or(host.as_str(), |(name, _)| name);
    allowed_hosts.iter().any(|entry| {
        if entry.contains(':') {
            *entry == host
        } else {
            entry == name
        }
    })
}

pub fn loopback_host_allowed(headers: &HeaderMap, configured_port: u16) -> bool {
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let allowed = [
        format!("127.0.0.1:{configured_port}"),
        format!("localhost:{configured_port}"),
        format!("[::1]:{configured_port}"),
    ];
    allowed
        .iter()
        .any(|candidate| host.eq_ignore_ascii_case(candidate))
}

fn origin_allowed(headers: &HeaderMap, allowed_origins: &[String]) -> bool {
    match headers.get(header::ORIGIN) {
        None => true,
        Some(origin) => origin
            .to_str()
            .ok()
            .is_some_and(|origin| allowed_origins.iter().any(|allowed| origin == allowed)),
    }
}

/// F-04 shared by HTTP resource reads and the worker's claim-time re-check.
#[derive(Debug, Clone)]
pub struct BackupPolicy {
    instances: InstanceRegistry,
}

impl BackupPolicy {
    pub fn new(instances: InstanceRegistry) -> Self {
        Self { instances }
    }

    pub fn authorize_resource(&self, requested_instance: &str) -> Result<(), ResourceDenied> {
        self.instances
            .get(requested_instance)
            .map(|_| ())
            .ok_or(ResourceDenied)
    }

    pub fn environment(&self, instance_id: &str) -> Option<crate::domain::instance::Environment> {
        self.instances
            .get(instance_id)
            .map(|instance| instance.environment)
    }

    pub fn instance_label(&self, instance_id: &str) -> Option<&str> {
        self.instances
            .get(instance_id)
            .map(|instance| instance.label.as_str())
    }
}

#[async_trait::async_trait]
impl ClaimPolicy for BackupPolicy {
    async fn authorize_resource(
        &self,
        instance_id: &str,
        _job_id: Uuid,
    ) -> Result<PolicyDecision, PolicyError> {
        Ok(if self.instances.get(instance_id).is_some() {
            PolicyDecision::Allowed
        } else {
            PolicyDecision::Denied
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(roles: &[&str]) -> AuthenticatedActor {
        AuthenticatedActor {
            user_id: "admin-sub".into(),
            email: None,
            primary_role: "authenticated".into(),
            app_roles: roles.iter().map(|role| (*role).into()).collect(),
        }
    }

    fn registry() -> InstanceRegistry {
        let dir = crate::test_temp_dir().join(format!("backup-policy-{}", Uuid::new_v4()));
        let config = crate::domain::instance::test_env::config(&dir, &dir.join("root"));
        InstanceRegistry::from_config(&config)
    }

    fn headers(host: &str, origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, host.parse().unwrap());
        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, origin.parse().unwrap());
        }
        headers
    }

    const ORIGINS: [&str; 1] = ["http://localhost:3002"];

    fn origins() -> Vec<String> {
        ORIGINS.iter().map(|o| (*o).to_owned()).collect()
    }

    fn loopback(
        actor: Option<&AuthenticatedActor>,
        headers: &HeaderMap,
        require_origin: bool,
    ) -> Result<(), AuthorizationFailure> {
        authorize_operation(
            actor,
            headers,
            require_origin,
            Transport::Loopback,
            8989,
            &[],
            &origins(),
        )
    }

    fn proxied(
        actor: Option<&AuthenticatedActor>,
        headers: &HeaderMap,
        hosts: &[&str],
    ) -> Result<(), AuthorizationFailure> {
        let hosts: Vec<String> = hosts.iter().map(|h| (*h).to_owned()).collect();
        authorize_operation(
            actor,
            headers,
            false,
            Transport::Proxied,
            8989,
            &hosts,
            &origins(),
        )
    }

    /// RK-03: `AuthenticatedActor::has_any_role(&[])` is true, so the in-handler re-assertion
    /// must use a non-empty role constant; an actor with no roles is still refused.
    #[test]
    fn rk03_role_reassertion_never_uses_an_empty_role_list() {
        assert!(!ADMIN_ROLE.is_empty());
        assert!(
            actor(&[]).has_any_role(&[]),
            "upstream semantics this guards against"
        );
        assert_eq!(
            loopback(Some(&actor(&[])), &headers("localhost:8989", None), false),
            Err(AuthorizationFailure::RoleRequired)
        );
    }

    #[test]
    fn ts59_requires_admin_then_loopback_host_and_exact_post_origin() {
        let allowed = ["my-headless-cms-administrator"];
        assert_eq!(
            loopback(None, &HeaderMap::new(), false),
            Err(AuthorizationFailure::RoleRequired)
        );
        assert_eq!(
            loopback(
                Some(&actor(&["my-headless-cms-writer"])),
                &headers("evil.example:8989", None),
                false
            ),
            Err(AuthorizationFailure::RoleRequired)
        );
        assert_eq!(
            loopback(
                Some(&actor(&allowed)),
                &headers("evil.example:8989", None),
                false
            ),
            Err(AuthorizationFailure::HostNotAllowed)
        );
        assert_eq!(
            loopback(
                Some(&actor(&allowed)),
                &headers("localhost:8989", Some("http://evil.example")),
                true
            ),
            Err(AuthorizationFailure::OriginNotAllowed)
        );
        // AC1: loopback bind needs no proto header; the port is part of the Host.
        assert!(loopback(
            Some(&actor(&allowed)),
            &headers("[::1]:8989", Some("http://localhost:3002")),
            true
        )
        .is_ok());
        assert!(loopback(
            Some(&actor(&allowed)),
            &headers("127.0.0.1:8989", None),
            true
        )
        .is_ok());
        assert_eq!(
            loopback(Some(&actor(&allowed)), &headers("localhost", None), false),
            Err(AuthorizationFailure::HostNotAllowed)
        );
    }

    /// AC1 (R1): proxied transport checks the Host allowlist, then the TLS marker.
    #[test]
    fn proxied_transport_needs_allowlisted_host_and_https_marker() {
        let admin = actor(&["my-headless-cms-administrator"]);
        let with_proto = |host: &str, proto: Option<&str>| {
            let mut h = headers(host, None);
            if let Some(proto) = proto {
                h.insert("x-forwarded-proto", proto.parse().unwrap());
            }
            h
        };
        let hosts = ["cms-api.example", "other.example:8443"];
        assert!(proxied(
            Some(&admin),
            &with_proto("cms-api.example", Some("https")),
            &hosts
        )
        .is_ok());
        // Port optional for a bare name, exact for `name:port`.
        assert!(proxied(
            Some(&admin),
            &with_proto("CMS-API.example:443", Some("HTTPS")),
            &hosts
        )
        .is_ok());
        assert!(proxied(
            Some(&admin),
            &with_proto("other.example:8443", Some("https")),
            &hosts
        )
        .is_ok());
        assert_eq!(
            proxied(
                Some(&admin),
                &with_proto("other.example:9", Some("https")),
                &hosts
            ),
            Err(AuthorizationFailure::HostNotAllowed)
        );
        assert_eq!(
            proxied(
                Some(&admin),
                &with_proto("evil.example", Some("https")),
                &hosts
            ),
            Err(AuthorizationFailure::HostNotAllowed)
        );
        // The loopback names are not implicitly allowed behind a proxy.
        assert_eq!(
            proxied(
                Some(&admin),
                &with_proto("localhost:8989", Some("https")),
                &hosts
            ),
            Err(AuthorizationFailure::HostNotAllowed)
        );
        for proto in [None, Some("http"), Some("https, http"), Some("")] {
            assert_eq!(
                proxied(Some(&admin), &with_proto("cms-api.example", proto), &hosts),
                Err(AuthorizationFailure::TlsRequired),
                "{proto:?}"
            );
        }
        // Two header lines are not a single trusted marker.
        let mut two = with_proto("cms-api.example", Some("https"));
        two.append("x-forwarded-proto", "http".parse().unwrap());
        assert_eq!(
            proxied(Some(&admin), &two, &hosts),
            Err(AuthorizationFailure::TlsRequired)
        );
        // Role first.
        assert_eq!(
            proxied(None, &with_proto("evil.example", None), &hosts),
            Err(AuthorizationFailure::RoleRequired)
        );
        assert_eq!(
            AuthorizationFailure::TlsRequired.reason_code(),
            "TLS_REQUIRED"
        );
        assert_eq!(
            AuthorizationFailure::TlsRequired.status(),
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn ts05b_claim_policy_rechecks_only_the_registered_instance() {
        let policy = BackupPolicy::new(registry());
        let id = Uuid::new_v4();
        assert_eq!(
            ClaimPolicy::authorize_resource(&policy, "local-1", id)
                .await
                .unwrap(),
            PolicyDecision::Allowed
        );
        assert_eq!(
            ClaimPolicy::authorize_resource(&policy, "foreign", id)
                .await
                .unwrap(),
            PolicyDecision::Denied
        );
    }
}
