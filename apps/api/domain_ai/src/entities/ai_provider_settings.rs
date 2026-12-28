//! SeaORM entity for the singleton `ai_provider_settings` row.

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "ai_provider_settings")]
#[serde(rename_all = "camelCase")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i16,
    pub provider: String,
    #[sea_orm(column_type = "Text")]
    pub endpoint_url: String,
    #[sea_orm(column_type = "Text")]
    pub model: String,
    #[sea_orm(column_type = "Text")]
    pub api_key_ciphertext: Option<String>,
    #[sea_orm(column_type = "Text")]
    pub api_key_key_id: Option<String>,
    pub api_key_alg_version: Option<i16>,
    pub api_key_updated_at: Option<DateTimeWithTimeZone>,
    pub updated_at: DateTimeWithTimeZone,
    #[sea_orm(column_type = "Text")]
    pub updated_by: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
