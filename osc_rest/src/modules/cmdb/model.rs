use std::net::IpAddr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::entities::rbac::nullable;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssetStatus {
    Online,
    #[default]
    Offline,
    Maintenance,
}

impl AssetStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Online => "ONLINE",
            Self::Offline => "OFFLINE",
            Self::Maintenance => "MAINTENANCE",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct StoreDTO {
    pub store_code: String,
    pub company_id: Uuid,
    pub area_id: Uuid,
    pub area_code: String,
    pub area_name: String,
    pub store_name: String,
    pub ip_address: Option<IpAddr>,
    pub phone_type: Option<String>,
    pub phone_number: Option<String>,
    pub phone_imei: Option<String>,
    pub status: AssetStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Deserialize, Serialize)]
pub struct StoreDetailsResponse {
    #[serde(flatten)]
    pub store: StoreDTO,
    pub pos: Vec<PosDTO>,
    pub accounts: Vec<AccountDTO>,
    pub edc: Vec<EdcDTO>,
    pub digisign: Option<DigisignDTO>,
}

#[derive(Deserialize, Serialize)]
pub struct PosDTO {
    pub pos_id: Uuid,
    pub pos_type: String,
    pub hardware_model: String,
    pub ram_capacity: Option<String>,
    pub printer_model: Option<String>,
    pub release_year: Option<i16>,
}

#[derive(Deserialize, Serialize)]
pub struct AccountDTO {
    pub account_id: Uuid,
    pub account_type: String,
    pub username: String,
    pub phone_number: Option<String>,
    pub sid: Option<String>,
    pub mid: Option<String>,
    pub merchant_uuid: Option<Uuid>,
}

#[derive(Deserialize, Serialize)]
pub struct EdcDTO {
    pub edc_id: Uuid,
    pub bank_name: String,
    pub edc_model: String,
    pub connection_type: String,
    pub connected_to: Option<String>,
    pub mid: Option<String>,
    pub tid: String,
}

#[derive(Deserialize, Serialize)]
pub struct DigisignDTO {
    pub ds_id: Uuid,
    pub pc_model: String,
    pub pc_serial_number: Option<String>,
    pub is_rented: bool,
    pub tv_count: i16,
    pub tv_units: Vec<TvDTO>,
}

#[derive(Deserialize, Serialize)]
pub struct TvDTO {
    pub brand: String,
    pub serial_number: String,
}

#[derive(Deserialize, Serialize)]
pub struct ServerDTO {
    pub server_id: Uuid,
    pub company_id: Uuid,
    #[serde(flatten)]
    pub data: ServerInput,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Deserialize, Serialize)]
pub struct ServerInput {
    pub hostname: String,
    pub ip_address: IpAddr,
    pub os_name: Option<String>,
    pub location: Option<String>,
    pub status: AssetStatus,
}

#[derive(Deserialize, Serialize)]
pub struct SubnetDTO {
    pub subnet_id: Uuid,
    pub company_id: Uuid,
    pub area_code: String,
    pub area_name: String,
    #[serde(flatten)]
    pub data: SubnetInput,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Deserialize, Serialize)]
pub struct SubnetInput {
    pub area_id: Uuid,
    pub store_code: Option<String>,
    pub subnet: String,
    pub gateway: Option<IpAddr>,
    pub vlan_id: Option<i32>,
    pub description: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateStoreRequest {
    pub store_code: String,
    pub area_id: Uuid,
    pub store_name: String,
    pub ip_address: Option<IpAddr>,
    pub phone_type: Option<String>,
    pub phone_number: Option<String>,
    pub phone_imei: Option<String>,
    #[serde(default)]
    pub status: AssetStatus,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateStoreRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store_name: Option<String>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub ip_address: Option<Option<IpAddr>>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub phone_type: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub phone_number: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub phone_imei: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<AssetStatus>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StoreListQuery {
    pub page: u32,
    pub page_size: u32,
    pub area_id: Option<Uuid>,
    pub area_code: Option<String>,
    pub q: Option<String>,
    pub store_name: Option<String>,
    pub sort: StoreSort,
    pub desc: bool,
}

impl Default for StoreListQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 25,
            area_id: None,
            area_code: None,
            q: None,
            store_name: None,
            sort: StoreSort::Code,
            desc: false,
        }
    }
}

#[derive(Serialize)]
pub struct StorePage {
    pub items: Vec<StoreDTO>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}

#[derive(Default, Deserialize)]
pub enum StoreSort {
    #[default]
    #[serde(rename = "store_code")]
    Code,
    #[serde(rename = "store_name")]
    Name,
    #[serde(rename = "area_code")]
    Area,
    #[serde(rename = "status")]
    Status,
}

#[derive(Serialize)]
pub struct StoreAreaOption {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

#[derive(Serialize)]
pub struct StoreOptions {
    pub areas: Vec<StoreAreaOption>,
    pub can_create: bool,
    pub can_update: bool,
    pub can_export: bool,
    pub can_export_digisign: bool,
}
