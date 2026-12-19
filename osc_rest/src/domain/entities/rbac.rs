use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UserStatus {
    #[default]
    Active,
    Inactive,
    Suspended,
}

impl UserStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Inactive => "INACTIVE",
            Self::Suspended => "SUSPENDED",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Action {
    View,
    Create,
    Update,
    Delete,
    Export,
}

impl Action {
    pub fn bit(self) -> i32 {
        match self {
            Self::View => 1,
            Self::Create => 2,
            Self::Update => 4,
            Self::Delete => 8,
            Self::Export => 16,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Section {
    AuditTrail,
    Documents,
    Financial,
    Ticketing,
    Reporting,
    Gateway,
    Telemetry,
    Uptime,
    Alerting,
    Siem,
    Pam,
    ReverseProxy,
    Settings,
    Users,
    AreaAccess,
    Roles,
    Servers,
    Stores,
    Ipam,
    Digisign,
}

impl Section {
    pub fn code(self) -> &'static str {
        match self {
            Self::AuditTrail => "SM03",
            Self::Documents => "DM01",
            Self::Financial => "FB01",
            Self::Ticketing => "TC01",
            Self::Reporting => "RP01",
            Self::Gateway => "GW01",
            Self::Telemetry => "MS01",
            Self::Uptime => "MS02",
            Self::Alerting => "MS03",
            Self::Siem => "SC01",
            Self::Pam => "PM01",
            Self::ReverseProxy => "NM01",
            Self::Settings => "SM00",
            Self::Users => "SM01",
            Self::AreaAccess => "SM04",
            Self::Roles => "SM02",
            Self::Servers => "AM04",
            Self::Stores => "AM05",
            Self::Ipam => "AM06",
            Self::Digisign => "AM07",
        }
    }

    pub fn legacy_code(self) -> Option<&'static str> {
        match self {
            Self::Servers => Some("CMDB01"),
            Self::Stores => Some("CMDB02"),
            Self::Ipam => Some("CMDB03"),
            Self::Digisign => Some("CMDB04"),
            _ => None,
        }
    }
}

#[derive(Serialize)]
pub struct UserDTO {
    pub user_id: Uuid,
    pub username: String,
    pub full_name: String,
    pub email: Option<String>,
    pub is_hris_user: bool,
    pub mfa_enabled: bool,
    pub primary_company_id: Option<Uuid>,
    pub primary_area_id: Option<Uuid>,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub role_assignments: Vec<RoleAssignment>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RoleAssignment {
    pub company_id: Uuid,
    pub role_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateUserRequest {
    pub username: String,
    #[serde(alias = "display_name")]
    pub full_name: String,
    pub email: Option<String>,
    pub password: Option<String>,
    #[serde(default)]
    pub is_hris_user: bool,
    pub primary_company_id: Option<Uuid>,
    pub primary_area_id: Option<Uuid>,
    #[serde(default)]
    pub status: UserStatus,
    pub role_assignments: Vec<RoleAssignment>,
}

pub(crate) fn nullable<'de, D, T>(input: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(input).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateUserRequest {
    pub username: Option<String>,
    #[serde(alias = "display_name")]
    pub full_name: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub email: Option<Option<String>>,
    pub password: Option<String>,
    pub is_hris_user: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    pub primary_company_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "nullable")]
    pub primary_area_id: Option<Option<Uuid>>,
    pub status: Option<UserStatus>,
    pub role_assignments: Option<Vec<RoleAssignment>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleMetadataRequest {
    pub role_code: String,
    pub role_name: String,
    pub description: Option<String>,
}

#[derive(Serialize)]
pub struct RoleDTO {
    pub role_id: Uuid,
    pub company_id: Option<Uuid>,
    pub role_code: String,
    pub role_name: String,
    pub description: Option<String>,
}

#[derive(Serialize)]
pub struct RoleOptions {
    pub modules: Vec<ModuleOption>,
    pub grantable: Vec<PermissionMatrixDTO>,
    pub can_create: bool,
    pub can_update: bool,
    pub can_delete: bool,
    pub can_export: bool,
}

#[derive(Serialize)]
pub struct ModuleOption {
    pub code: String,
    pub name: String,
    pub submodules: Vec<SubmoduleOption>,
}

#[derive(Serialize)]
pub struct SubmoduleOption {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionMatrixDTO {
    pub sub_module_id: Uuid,
    pub can_view: bool,
    pub can_create: bool,
    pub can_update: bool,
    pub can_delete: bool,
    pub can_export: bool,
}

impl PermissionMatrixDTO {
    pub fn from_bits(sub_module_id: Uuid, bits: i32) -> Self {
        let has = |action: Action| bits & action.bit() != 0;
        Self {
            sub_module_id,
            can_view: has(Action::View),
            can_create: has(Action::Create),
            can_update: has(Action::Update),
            can_delete: has(Action::Delete),
            can_export: has(Action::Export),
        }
    }

    pub fn bits(&self) -> i32 {
        [
            (self.can_view, Action::View),
            (self.can_create, Action::Create),
            (self.can_update, Action::Update),
            (self.can_delete, Action::Delete),
            (self.can_export, Action::Export),
        ]
        .into_iter()
        .filter_map(|(allowed, action)| allowed.then_some(action.bit()))
        .fold(0, |bits, bit| bits | bit)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplacePermissions {
    pub permissions: Vec<PermissionMatrixDTO>,
}

#[derive(Deserialize)]
#[serde(default)]
pub struct UserListQuery {
    pub page: u32,
    pub page_size: u32,
    pub role_id: Option<Uuid>,
    pub status: Option<UserStatus>,
    pub q: Option<String>,
    pub sort: UserSort,
    pub desc: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserSort {
    #[default]
    Username,
    FullName,
    Status,
    CreatedAt,
}

impl Default for UserListQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 25,
            role_id: None,
            status: None,
            q: None,
            sort: UserSort::Username,
            desc: false,
        }
    }
}

#[derive(Serialize)]
pub struct UserPage {
    pub items: Vec<UserDTO>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}

#[derive(Serialize)]
pub struct DelegableArea {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub active: bool,
    pub assigned: bool,
    pub all_stores: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaAccessChange {
    pub add: Vec<Uuid>,
    pub remove: Vec<Uuid>,
}

#[derive(Serialize)]
pub struct UserFormOptions {
    pub actor_id: Uuid,
    pub can_view_area_access: bool,
    pub can_manage_area_access: bool,
    pub areas: Vec<AreaOption>,
    pub roles: Vec<RoleDTO>,
    pub can_create: bool,
    pub can_update: bool,
    pub can_export: bool,
}

#[derive(Serialize)]
pub struct AreaOption {
    pub id: Uuid,
    pub name: String,
}

#[derive(Clone, Copy, Debug)]
pub enum RbacError {
    Forbidden,
    Invalid,
    NotFound,
    Conflict,
    Unavailable,
    Internal,
}
