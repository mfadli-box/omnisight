use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ReportFormat {
    Pdf,
    Xlsx,
}

impl ReportFormat {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Xlsx => "xlsx",
        }
    }

    pub(crate) fn mime(self) -> &'static str {
        match self {
            Self::Pdf => "application/pdf",
            Self::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct ReportTemplateDTO {
    pub template_id: Uuid,
    pub company_id: Uuid,
    pub code: String,
    pub name: String,
    pub format_type: ReportFormat,
    pub parameters_schema: Value,
    pub is_active: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerateReportRequest {
    pub template_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

#[derive(Deserialize, Serialize)]
pub struct ReportJobDTO {
    pub job_id: Uuid,
    pub company_id: Uuid,
    pub template_id: Uuid,
    pub requested_by_user_id: Uuid,
    pub status: String,
    pub from_date: NaiveDate,
    pub to_date: NaiveDate,
    pub file_size_bytes: Option<i64>,
    pub error_message: Option<String>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize, Serialize)]
pub struct DailySummaryDTO {
    pub summary_id: Uuid,
    pub company_id: Uuid,
    pub summary_date: NaiveDate,
    pub total_assets: i64,
    pub active_monitors: i64,
    pub uptime_percentage: Option<f64>,
    pub total_tickets_opened: i64,
    pub total_tickets_resolved: i64,
    pub total_security_events: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize, Serialize)]
pub struct MonthlySummaryDTO {
    pub summary_id: Uuid,
    pub company_id: Uuid,
    pub summary_year: i32,
    pub summary_month: i32,
    pub total_depreciated_cost: String,
    pub digisign_rental_cost: String,
    pub sla_compliance_rate: Option<f64>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Copy)]
pub(crate) struct ReportScope {
    pub company_id: Uuid,
    pub user_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum ReportKind {
    ExecutiveSummary,
    AssetUtilization,
    TicketSla,
    SecurityAudit,
    DataExport,
}

#[derive(Deserialize)]
pub(crate) struct ClaimedReport {
    #[serde(flatten)]
    pub job: ReportJobDTO,
    pub lease_id: Uuid,
    pub code: ReportKind,
    pub name: String,
    pub format_type: ReportFormat,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SummaryQuery {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ReportPageQuery {
    pub page: u32,
    pub page_size: u32,
}

impl Default for ReportPageQuery {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 25,
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct ReportPage {
    pub items: Vec<ReportJobDTO>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Debug)]
pub(crate) enum ReportError {
    Invalid,
    NotFound,
    NotReady,
    Unavailable,
    TooManyRows,
}

pub(crate) struct ReportTable {
    pub title: &'static str,
    pub headers: &'static [&'static str],
    pub rows: Vec<Vec<Value>>,
}
