use sea_orm::entity::prelude::*;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize)]
#[sea_orm(table_name = "user_connections")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub source_wallet: String,
    pub destination_wallet: String,
    pub total_volume_lamports: i64,
    pub connection_risk_weight: f32,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
