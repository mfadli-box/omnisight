use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(crate) struct FinancialScope {
    pub company_id: Uuid,
    pub user_id: Uuid,
}

#[derive(Debug, PartialEq, Eq)]
pub enum FinancialError {
    Invalid,
    NotFound,
    Conflict,
    Unavailable,
}

#[derive(Deserialize, Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Deserialize, Serialize)]
pub struct AssetCostDTO {
    pub cost_id: Uuid,
    pub company_id: Uuid,
    pub asset_id: Uuid,
    pub store_id: Option<String>,
    pub area_id: Option<Uuid>,
    pub category: String,
    pub purchase_cost: String,
    pub currency: String,
    pub purchase_date: NaiveDate,
    pub warranty_expiry_date: Option<NaiveDate>,
    pub depreciation_months: i32,
    pub depreciation_method: String,
    pub salvage_value: String,
    pub book_value: Option<String>,
    pub is_active: bool,
}

#[derive(Deserialize, Serialize)]
pub struct DigisignRentalDTO {
    pub rental_id: Uuid,
    pub company_id: Uuid,
    pub store_id: String,
    pub vendor_name: String,
    pub monthly_fee: String,
    pub currency: String,
    pub contract_start: NaiveDate,
    pub contract_end: NaiveDate,
    pub billing_cycle: BillingCycle,
    pub payment_status: String,
    pub next_billing_date: Option<NaiveDate>,
    pub billing_cycle_fee: String,
}

#[derive(Deserialize, Serialize)]
pub struct OperationalExpenseDTO {
    pub expense_id: Uuid,
    pub company_id: Uuid,
    pub asset_id: Option<Uuid>,
    pub store_id: Option<String>,
    pub expense_type: String,
    pub amount: String,
    pub currency: String,
    pub expense_date: NaiveDate,
    pub description: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct CostTotals {
    pub currency: String,
    pub purchase_cost: String,
    pub operational_expenses: String,
    pub recurring_fees: String,
    pub total_cost: String,
}

#[derive(Serialize)]
pub struct AllocationDTO {
    pub area_id: Option<Uuid>,
    pub category: String,
    #[serde(flatten)]
    pub costs: CostTotals,
}

#[derive(Serialize)]
pub struct MonthlyCostDTO {
    pub month: NaiveDate,
    #[serde(flatten)]
    pub costs: CostTotals,
}

#[derive(Serialize)]
pub struct CostSummaryDTO {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub totals: Vec<CostTotals>,
    pub by_area_category: Vec<AllocationDTO>,
    pub monthly_projection: Vec<MonthlyCostDTO>,
}

// Mempertahankan desimal dari JSON angka maupun string tanpa konversi ke float.
#[derive(Deserialize)]
#[serde(transparent)]
pub struct MoneyInput(Box<serde_json::value::RawValue>);

impl MoneyInput {
    pub(crate) fn decimal(&self) -> Option<String> {
        let raw = self.0.get();
        let value = if raw.starts_with('"') {
            serde_json::from_str::<String>(raw).ok()?
        } else {
            raw.to_owned()
        };
        let (whole, fraction) = value.split_once('.').unwrap_or((&value, ""));
        let valid = (1..=14).contains(&whole.len())
            && fraction.len() <= 4
            && (!value.contains('.') || !fraction.is_empty())
            && whole
                .bytes()
                .chain(fraction.bytes())
                .all(|byte| byte.is_ascii_digit())
            && whole
                .bytes()
                .chain(fraction.bytes())
                .any(|byte| byte != b'0');
        valid.then_some(value)
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BillingCycle {
    Monthly,
    Quarterly,
    Annual,
}

impl BillingCycle {
    pub(crate) fn months(self) -> u32 {
        match self {
            Self::Monthly => 1,
            Self::Quarterly => 3,
            Self::Annual => 12,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Monthly => "MONTHLY",
            Self::Quarterly => "QUARTERLY",
            Self::Annual => "ANNUAL",
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentStatus {
    #[default]
    Pending,
    Paid,
    Overdue,
}

impl PaymentStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Paid => "PAID",
            Self::Overdue => "OVERDUE",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateExpenseRequest {
    pub asset_id: Option<Uuid>,
    pub store_id: Option<String>,
    pub expense_type: String,
    pub amount: MoneyInput,
    pub currency: Option<String>,
    pub expense_date: NaiveDate,
    pub description: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateRentalRequest {
    pub store_id: String,
    pub vendor_name: String,
    pub monthly_fee: MoneyInput,
    pub currency: Option<String>,
    pub contract_start: NaiveDate,
    pub contract_end: NaiveDate,
    pub billing_cycle: BillingCycle,
    #[serde(default)]
    pub payment_status: PaymentStatus,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListQuery {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub store_id: Option<String>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub as_of: Option<NaiveDate>,
}

pub(crate) struct ListFilter {
    pub page: u32,
    pub page_size: u32,
    pub store_id: Option<String>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub as_of: NaiveDate,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SummaryQuery {
    pub store_id: Option<String>,
    pub asset_id: Option<Uuid>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

pub(crate) struct SummaryFilter {
    pub store_id: Option<String>,
    pub asset_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: NaiveDate,
}
