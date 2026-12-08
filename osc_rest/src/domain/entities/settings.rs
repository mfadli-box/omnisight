use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::rbac::nullable;

#[derive(Deserialize, Serialize)]
pub struct CompanyDTO {
    pub company_id: Uuid,
    pub company_code: String,
    pub company_name: String,
    pub hris_link: Option<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CompanyListQuery {
    pub include_inactive: bool,
}

#[derive(Serialize)]
pub struct SettingsOptions {
    pub can_create_company: bool,
    pub can_update_company: bool,
    pub can_create_area: bool,
    pub can_update_area: bool,
    pub can_export: bool,
}

#[derive(Deserialize, Serialize)]
pub struct AreaDTO {
    pub area_id: Uuid,
    pub company_id: Uuid,
    pub area_code: String,
    pub area_name: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn active_by_default() -> bool {
    true
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreateCompanyRequest {
    pub company_code: String,
    pub company_name: String,
    pub hris_link: Option<String>,
    #[serde(default = "active_by_default")]
    pub is_active: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateCompanyRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub company_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub company_name: Option<String>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub hris_link: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateAreaRequest {
    pub area_code: String,
    pub area_name: String,
    #[serde(default = "active_by_default")]
    pub is_active: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateAreaRequest {
    pub area_code: Option<String>,
    pub area_name: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AreaListQuery {
    pub page: u32,
    pub page_size: u32,
    pub q: Option<String>,
    pub is_active: Option<bool>,
    pub code: Option<String>,
    pub name: Option<String>,
    pub sort: AreaSort,
    pub desc: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AreaSort {
    #[default]
    AreaCode,
    AreaName,
    IsActive,
}

impl AreaSort {
    pub fn column(&self) -> &'static str {
        match self {
            Self::AreaCode => "area_code",
            Self::AreaName => "area_name",
            Self::IsActive => "is_active",
        }
    }
}

impl Default for AreaListQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 25,
            q: None,
            is_active: None,
            code: None,
            name: None,
            sort: AreaSort::default(),
            desc: false,
        }
    }
}

#[derive(Serialize)]
pub struct AreaPage {
    pub items: Vec<AreaDTO>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}
