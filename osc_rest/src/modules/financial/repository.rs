use chrono::NaiveDate;
use sqlx::{postgres::PgRow, types::Json, PgPool, Postgres, Row, Transaction};

use super::model::{
    AllocationDTO, AssetCostDTO, CostSummaryDTO, CostTotals, CreateExpenseRequest,
    CreateRentalRequest, DigisignRentalDTO, FinancialError, FinancialScope, ListFilter,
    MonthlyCostDTO, OperationalExpenseDTO, Page, SummaryFilter,
};

pub struct FinancialRepository(pub PgPool);

const RENTAL_FIELDS: &str = "rental_id, company_id, store_id, vendor_name, monthly_fee::text,
    currency, contract_start, contract_end, billing_cycle, payment_status,
    NULL::date AS next_billing_date,
    (monthly_fee * CASE billing_cycle WHEN 'ANNUAL' THEN 12 WHEN 'QUARTERLY' THEN 3 ELSE 1 END)::text
        AS billing_cycle_fee";

fn database_error(error: sqlx::Error) -> FinancialError {
    let state = error.as_database_error().and_then(|error| error.code());
    match state.as_deref() {
        Some("23503") => FinancialError::NotFound,
        Some("23505") => FinancialError::Conflict,
        Some("23514" | "22003" | "22P02") => FinancialError::Invalid,
        _ => {
            tracing::error!(sqlstate = ?state, "FB01 PostgreSQL operation failed");
            FinancialError::Unavailable
        }
    }
}

impl FinancialRepository {
    async fn scoped(
        &self,
        scope: FinancialScope,
    ) -> Result<Transaction<'_, Postgres>, FinancialError> {
        let mut tx = self.0.begin().await.map_err(database_error)?;
        sqlx::query(
            "SELECT set_config('omnisight.company_id', $1, true),
                    set_config('omnisight.user_id', $2, true),
                    set_config('omnisight.area_id', '', true)",
        )
        .bind(scope.company_id.to_string())
        .bind(scope.user_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        Ok(tx)
    }

    pub(crate) async fn costs(
        &self,
        scope: FinancialScope,
        filter: ListFilter,
    ) -> Result<Page<AssetCostDTO>, FinancialError> {
        let mut tx = self.scoped(scope).await?;
        ensure_store(&mut tx, scope, filter.store_id.as_deref()).await?;
        let Json(page) = sqlx::query_scalar(
            "WITH matching AS NOT MATERIALIZED (
                 SELECT a.*, s.area_id
                 FROM public.dat_asset_costs a
                 LEFT JOIN public.dat_store s ON s.company_id = a.company_id AND s.store_code = a.store_id
                 WHERE a.company_id = $1 AND ($2::text IS NULL OR a.store_id = $2)
                   AND ($3::date IS NULL OR a.purchase_date >= $3)
                   AND ($4::date IS NULL OR a.purchase_date <= $4)
             ), page AS (
                 SELECT cost_id, company_id, asset_id, store_id, area_id, category, purchase_cost::text,
                     currency, purchase_date, warranty_expiry_date, depreciation_months,
                     depreciation_method, salvage_value::text, is_active,
                     public.calculate_asset_depreciation(asset_id, $5)::text AS book_value
                 FROM (SELECT * FROM matching ORDER BY purchase_date DESC, cost_id DESC
                       LIMIT $7 OFFSET (($6::bigint - 1) * $7)) limited
             )
             SELECT json_build_object(
                 'items', COALESCE((SELECT json_agg(page ORDER BY purchase_date DESC, cost_id DESC) FROM page), '[]'),
                 'total', (SELECT count(*) FROM matching), 'page', $6::bigint, 'page_size', $7::bigint
             )",
        )
        .bind(scope.company_id)
        .bind(filter.store_id)
        .bind(filter.from)
        .bind(filter.to)
        .bind(filter.as_of)
        .bind(i64::from(filter.page))
        .bind(i64::from(filter.page_size))
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(page)
    }

    pub(crate) async fn rentals(
        &self,
        scope: FinancialScope,
        filter: ListFilter,
    ) -> Result<Page<DigisignRentalDTO>, FinancialError> {
        let mut tx = self.scoped(scope).await?;
        ensure_store(&mut tx, scope, filter.store_id.as_deref()).await?;
        let Json(page) = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "WITH matching AS NOT MATERIALIZED (
                 SELECT * FROM public.trx_digisign_rentals
                 WHERE company_id = $1 AND ($2::text IS NULL OR store_id = $2)
                   AND ($3::date IS NULL OR contract_end >= $3)
                   AND ($4::date IS NULL OR contract_start <= $4)
             ), page AS (
                 SELECT {RENTAL_FIELDS} FROM matching ORDER BY contract_start DESC, rental_id DESC
                 LIMIT $6 OFFSET (($5::bigint - 1) * $6)
             )
             SELECT json_build_object(
                 'items', COALESCE((SELECT json_agg(page ORDER BY contract_start DESC, rental_id DESC) FROM page), '[]'),
                 'total', (SELECT count(*) FROM matching), 'page', $5::bigint, 'page_size', $6::bigint
             )",
        )))
        .bind(scope.company_id)
        .bind(filter.store_id)
        .bind(filter.from)
        .bind(filter.to)
        .bind(i64::from(filter.page))
        .bind(i64::from(filter.page_size))
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(page)
    }

    pub(crate) async fn create_expense(
        &self,
        scope: FinancialScope,
        request: CreateExpenseRequest,
        amount: String,
    ) -> Result<OperationalExpenseDTO, FinancialError> {
        let mut tx = self.scoped(scope).await?;
        let (store_id, currency) = if let Some(asset_id) = request.asset_id {
            let (store, asset_currency): (Option<String>, String) = sqlx::query_as(
                "SELECT store_id, currency FROM public.dat_asset_costs
                 WHERE company_id = $1 AND asset_id = $2",
            )
            .bind(scope.company_id)
            .bind(asset_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?
            .ok_or(FinancialError::NotFound)?;
            if request.store_id.is_some() && request.store_id != store {
                return Err(FinancialError::NotFound);
            }
            (store, request.currency.unwrap_or(asset_currency))
        } else {
            (
                request.store_id,
                request.currency.unwrap_or_else(|| "IDR".into()),
            )
        };
        ensure_store(&mut tx, scope, store_id.as_deref()).await?;
        let Json(expense) = sqlx::query_scalar(
            "WITH expense AS (
                 INSERT INTO public.trx_operational_expenses
                     (company_id, asset_id, store_id, expense_type, amount, currency, expense_date, description)
                 VALUES ($1, $2, $3, $4, $5::text::numeric, $6, $7, $8)
                 RETURNING expense_id, company_id, asset_id, store_id, expense_type, amount::text,
                     currency, expense_date, description
             )
             SELECT to_jsonb(expense) FROM expense",
        )
        .bind(scope.company_id)
        .bind(request.asset_id)
        .bind(store_id)
        .bind(request.expense_type)
        .bind(amount)
        .bind(currency)
        .bind(request.expense_date)
        .bind(request.description)
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(expense)
    }

    pub(crate) async fn create_rental(
        &self,
        scope: FinancialScope,
        request: CreateRentalRequest,
        monthly_fee: String,
    ) -> Result<DigisignRentalDTO, FinancialError> {
        let mut tx = self.scoped(scope).await?;
        ensure_store(&mut tx, scope, Some(&request.store_id)).await?;
        let Json(rental) = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "WITH rental AS (
                INSERT INTO public.trx_digisign_rentals
                    (company_id, store_id, vendor_name, monthly_fee, currency, contract_start,
                     contract_end, billing_cycle, payment_status)
                VALUES ($1, $2, $3, $4::text::numeric, $5, $6, $7, $8, $9)
                RETURNING {RENTAL_FIELDS}
             )
             SELECT to_jsonb(rental) FROM rental",
        )))
        .bind(scope.company_id)
        .bind(request.store_id)
        .bind(request.vendor_name)
        .bind(monthly_fee)
        .bind(request.currency.unwrap_or_else(|| "IDR".into()))
        .bind(request.contract_start)
        .bind(request.contract_end)
        .bind(request.billing_cycle.as_str())
        .bind(request.payment_status.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        Ok(rental)
    }

    pub(crate) async fn summary(
        &self,
        scope: FinancialScope,
        filter: SummaryFilter,
    ) -> Result<CostSummaryDTO, FinancialError> {
        let mut tx = self.scoped(scope).await?;
        ensure_store(&mut tx, scope, filter.store_id.as_deref()).await?;
        let rows = sqlx::query(SUMMARY_SQL)
            .bind(scope.company_id)
            .bind(filter.store_id)
            .bind(filter.from)
            .bind(filter.to)
            .bind(filter.asset_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(database_error)?;
        tx.commit().await.map_err(database_error)?;
        let mut summary = CostSummaryDTO {
            from: filter.from,
            to: filter.to,
            totals: Vec::new(),
            by_area_category: Vec::new(),
            monthly_projection: Vec::new(),
        };
        for row in rows {
            add_summary_row(&mut summary, row).map_err(database_error)?;
        }
        Ok(summary)
    }
}

async fn ensure_store(
    tx: &mut Transaction<'_, Postgres>,
    scope: FinancialScope,
    store_id: Option<&str>,
) -> Result<(), FinancialError> {
    if let Some(store_id) = store_id {
        sqlx::query_scalar::<_, i32>(
            "SELECT 1 FROM public.dat_store WHERE company_id = $1 AND store_code = $2",
        )
        .bind(scope.company_id)
        .bind(store_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(database_error)?
        .ok_or(FinancialError::NotFound)?;
    }
    Ok(())
}

fn add_summary_row(summary: &mut CostSummaryDTO, row: PgRow) -> Result<(), sqlx::Error> {
    let costs = CostTotals {
        currency: row.try_get("currency")?,
        purchase_cost: row.try_get("purchase_cost")?,
        operational_expenses: row.try_get("operational_expenses")?,
        recurring_fees: row.try_get("recurring_fees")?,
        total_cost: row.try_get("total_cost")?,
    };
    if let Some(month) = row.try_get::<Option<NaiveDate>, _>("month")? {
        summary
            .monthly_projection
            .push(MonthlyCostDTO { month, costs });
    } else if let Some(category) = row.try_get::<Option<String>, _>("category")? {
        summary.by_area_category.push(AllocationDTO {
            area_id: row.try_get("area_id")?,
            category,
            costs,
        });
    } else {
        summary.totals.push(costs);
    }
    Ok(())
}

const SUMMARY_SQL: &str = "
WITH months AS (
    SELECT month::date AS month, (month + interval '1 month')::date - 1 AS last_day
    FROM generate_series(date_trunc('month', $3::date::timestamp),
                         date_trunc('month', $4::date::timestamp), interval '1 month') AS m(month)
), facts AS (
    SELECT date_trunc('month', a.purchase_date::timestamp)::date AS month, s.area_id, a.category, a.currency,
           a.purchase_cost AS purchase, 0::numeric AS expense, 0::numeric AS rental
    FROM public.dat_asset_costs a
    LEFT JOIN public.dat_store s ON s.company_id = a.company_id AND s.store_code = a.store_id
    WHERE a.company_id = $1 AND ($2::text IS NULL OR a.store_id = $2)
      AND a.purchase_date BETWEEN $3 AND $4 AND ($5::uuid IS NULL OR a.asset_id = $5)

    UNION ALL

    SELECT date_trunc('month', e.expense_date::timestamp)::date, s.area_id, COALESCE(a.category, 'STORE_OPERATIONS'),
           e.currency, 0, e.amount, 0
    FROM public.trx_operational_expenses e
    LEFT JOIN public.dat_asset_costs a ON a.company_id = e.company_id AND a.asset_id = e.asset_id
    LEFT JOIN public.dat_store s ON s.company_id = e.company_id AND s.store_code = e.store_id
    WHERE e.company_id = $1 AND ($2::text IS NULL OR e.store_id = $2)
      AND e.expense_date BETWEEN $3 AND $4 AND ($5::uuid IS NULL OR e.asset_id = $5)

    UNION ALL

    SELECT m.month, s.area_id, 'DIGISIGN_RENTAL', r.currency, 0, 0,
           div(r.monthly_fee * (least(r.contract_end, m.last_day, $4) - greatest(r.contract_start, m.month, $3) + 1)
               * 20000 + (m.last_day - m.month + 1), (m.last_day - m.month + 1) * 2) * 0.0001
    FROM public.trx_digisign_rentals r
    JOIN public.dat_store s ON s.company_id = r.company_id AND s.store_code = r.store_id
    JOIN months m ON r.contract_start <= m.last_day AND r.contract_end >= m.month
    WHERE r.company_id = $1 AND ($2::text IS NULL OR r.store_id = $2)
      AND r.contract_start <= $4 AND r.contract_end >= $3 AND $5::uuid IS NULL
)
SELECT currency, month, area_id, category,
       sum(purchase)::text AS purchase_cost, sum(expense)::text AS operational_expenses,
       sum(rental)::text AS recurring_fees, sum(purchase + expense + rental)::text AS total_cost
FROM facts GROUP BY GROUPING SETS ((currency), (currency, area_id, category), (currency, month))
ORDER BY currency, month, area_id, category";
