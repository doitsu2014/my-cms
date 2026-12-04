//! Server-side instance allowlist (R2, BR-01, BR-02). The browser only ever sends an
//! instance id; connection data lives in [`InstanceSecrets`], which is not `Serialize` and
//! has a redacted `Debug`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::config::BackupConfig;

/// A value that must never reach a log, audit row, response or package: `Debug` is redacted
/// and there is no `Serialize`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    Local,
    Staging,
    Production,
}

impl Environment {
    pub fn as_str(self) -> &'static str {
        match self {
            Environment::Local => "local",
            Environment::Staging => "staging",
            Environment::Production => "production",
        }
    }
}

/// Connection data of one instance. Read only by the capture and restore adapters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceSecrets {
    pub db_url: Secret,
    pub storage_url: Secret,
    pub service_role_key: Secret,
    pub app_schemas: Vec<String>,
}

/// One validated entry of the instances file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceDef {
    pub id: String,
    pub label: String,
    pub environment: Environment,
    pub secrets: InstanceSecrets,
}

/// Public, secret-free view of an instance (`GET /backup/instances`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupInstance {
    pub id: String,
    pub label: String,
    pub environment: Environment,
    pub operations: [&'static str; 2],
    pub capabilities: Capabilities,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Capabilities {
    pub create: bool,
    pub upload: bool,
    pub preflight: bool,
    pub restore: bool,
    pub download: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceRegistry {
    instances: Vec<BackupInstance>,
    secrets: HashMap<String, InstanceSecrets>,
}

impl InstanceRegistry {
    pub fn from_config(config: &BackupConfig) -> Self {
        Self::from_defs(config.instances())
    }

    pub fn from_defs(defs: &[InstanceDef]) -> Self {
        let mut instances = Vec::new();
        let mut secrets = HashMap::new();
        for def in defs {
            instances.push(BackupInstance {
                id: def.id.clone(),
                label: def.label.clone(),
                environment: def.environment,
                operations: ["backup", "restore"],
                capabilities: Capabilities {
                    create: true,
                    upload: true,
                    preflight: true,
                    // R14: restore into production stays disabled in code.
                    restore: def.environment != Environment::Production,
                    download: true,
                },
            });
            secrets.insert(def.id.clone(), def.secrets.clone());
        }
        Self { instances, secrets }
    }

    pub fn list(&self) -> &[BackupInstance] {
        &self.instances
    }

    pub fn get(&self, id: &str) -> Option<&BackupInstance> {
        self.instances.iter().find(|instance| instance.id == id)
    }

    /// Connection data, for the adapters only.
    pub fn secrets(&self, id: &str) -> Option<&InstanceSecrets> {
        self.secrets.get(id)
    }

    pub fn ids(&self) -> Vec<String> {
        self.instances
            .iter()
            .map(|instance| instance.id.clone())
            .collect()
    }
}

/// Test helper: an enabled configuration over a temp directory with the given instances
/// (`id`, `environment`) and a valid encryption key. Shared by the unit tests.
#[cfg(test)]
pub(crate) mod test_env {
    use std::collections::HashMap;
    use std::path::Path;

    pub const KEY_B64: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    fn write_private(path: &Path, content: &str) {
        std::fs::write(path, content).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    /// Writes the instances and key files under `dir` and returns the env map for
    /// `BackupConfig::load`. `root` is the staging root.
    pub fn env(dir: &Path, root: &Path, instances: &[(&str, &str)]) -> HashMap<String, String> {
        std::fs::create_dir_all(dir).unwrap();
        let entries: Vec<String> = instances
            .iter()
            .map(|(id, environment)| {
                let tls = if *environment == "local" {
                    ""
                } else {
                    "?sslmode=require"
                };
                let scheme = if *environment == "local" {
                    "http"
                } else {
                    "https"
                };
                format!(
                    r#"{{"id":"{id}","label":"Instance {id}","environment":"{environment}","db_url":"postgres://postgres:db-canary-password@127.0.0.1:5432/postgres{tls}","storage_url":"{scheme}://127.0.0.1:5000","service_role_key":"service-canary-key","app_schemas":["public"]}}"#
                )
            })
            .collect();
        let instances_file = dir.join("backup_instances");
        write_private(&instances_file, &format!("[{}]", entries.join(",")));
        let key_file = dir.join("backup_encryption_key");
        write_private(&key_file, KEY_B64);
        [
            ("BACKUP_ENABLED", "true".to_string()),
            (
                "BACKUP_INSTANCES_FILE",
                instances_file.to_string_lossy().into_owned(),
            ),
            (
                "BACKUP_ENCRYPTION_KEY_FILE",
                key_file.to_string_lossy().into_owned(),
            ),
            ("BACKUP_ENCRYPTION_KEY_ID", "test-key-1".to_string()),
            ("BACKUP_STORAGE_ROOT", root.to_string_lossy().into_owned()),
            (
                "BACKUP_ALLOWED_ORIGINS",
                "http://localhost:3002".to_string(),
            ),
            ("BACKUP_REQUEST_TIMEOUT_SECS", "30".to_string()),
            ("BACKUP_MAX_HEADER_BYTES", "16384".to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }

    /// An enabled config for a single `local-1` instance, loopback bind.
    pub fn config(dir: &Path, root: &Path) -> crate::domain::config::BackupConfig {
        let env = env(dir, root, &[("local-1", "local")]);
        match crate::domain::config::BackupConfig::load(|k| env.get(k).cloned(), "127.0.0.1") {
            crate::domain::config::BackupConfigState::Enabled(config) => config,
            crate::domain::config::BackupConfigState::Disabled { reason } => {
                panic!("test config must be enabled, got {reason:?}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry(instances: &[(&str, &str)]) -> InstanceRegistry {
        let dir = crate::test_temp_dir().join(format!("backup-instance-{}", uuid::Uuid::new_v4()));
        let root = dir.join("root");
        let env = test_env::env(&dir, &root, instances);
        match BackupConfig::load(|k| env.get(k).cloned(), "127.0.0.1") {
            crate::domain::config::BackupConfigState::Enabled(config) => {
                InstanceRegistry::from_config(&config)
            }
            other => panic!("test config must be enabled, got {other:?}"),
        }
    }

    #[test]
    fn registry_lists_every_allowlisted_instance_without_secrets() {
        let registry = registry(&[("local-1", "local"), ("stg-1", "staging")]);
        assert_eq!(registry.list().len(), 2);
        let json = serde_json::to_string(registry.list()).unwrap();
        for forbidden in [
            "db_url",
            "storage_url",
            "service_role_key",
            "db-canary-password",
            "service-canary-key",
            "127.0.0.1",
        ] {
            assert!(!json.contains(forbidden), "{forbidden} leaked: {json}");
        }
        assert_eq!(
            registry.get("stg-1").unwrap().environment,
            Environment::Staging
        );
        assert!(registry.get("another-instance").is_none());
        assert_eq!(registry.list()[0].operations, ["backup", "restore"]);
    }

    #[test]
    fn production_restore_capability_is_false_in_code() {
        let registry = registry(&[("local-1", "local"), ("prod-1", "production")]);
        assert!(registry.get("local-1").unwrap().capabilities.restore);
        let prod = registry.get("prod-1").unwrap();
        assert!(!prod.capabilities.restore);
        assert!(prod.capabilities.create);
    }

    #[test]
    fn secrets_are_redacted_in_debug_and_only_reachable_by_id() {
        let registry = registry(&[("local-1", "local")]);
        let debug = format!("{registry:?}");
        assert!(!debug.contains("db-canary-password"), "{debug}");
        assert!(!debug.contains("service-canary-key"), "{debug}");
        assert!(registry.secrets("local-1").is_some());
        assert!(registry.secrets("other").is_none());
    }
}
