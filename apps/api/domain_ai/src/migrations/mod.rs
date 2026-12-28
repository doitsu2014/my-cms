use sea_orm_migration::prelude::*;

pub mod m20261228_000001_ai_provider_settings;
pub mod m20261228_000002_ai_rate_limit_events;

pub const AI_MIGRATION_IDS: &[&str] = &[
    "m20261228_000001_ai_provider_settings",
    "m20261228_000002_ai_rate_limit_events",
];

#[derive(Debug)]
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    /// AI keeps its own migration table; posts owns sea-orm's default `seaql_migrations`.
    fn migration_table_name() -> DynIden {
        Alias::new("seaql_migrations_ai").into_iden()
    }

    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261228_000001_ai_provider_settings::Migration),
            Box::new(m20261228_000002_ai_rate_limit_events::Migration),
        ]
    }
}

pub fn migration_descriptors() -> Vec<domain_interface::MigrationDescriptor> {
    AI_MIGRATION_IDS
        .iter()
        .map(|id| domain_interface::MigrationDescriptor {
            id,
            depends_on: &[],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm_migration::prelude::Iden;

    #[test]
    fn ai_uses_its_own_migration_table() {
        assert_eq!(
            Iden::to_string(&*Migrator::migration_table_name()),
            "seaql_migrations_ai"
        );
    }

    #[test]
    fn descriptors_match_declared_identities() {
        let descriptors = migration_descriptors();
        let ids: Vec<&str> = descriptors.iter().map(|d| d.id).collect();
        assert_eq!(ids, AI_MIGRATION_IDS);
    }
}
