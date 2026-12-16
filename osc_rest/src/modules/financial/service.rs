use chrono::{Datelike, Months, NaiveDate, Utc};

use crate::{
    modules::financial::model::{
        AssetCostDTO, BillingCycle, CostSummaryDTO, CreateExpenseRequest, CreateRentalRequest,
        DigisignRentalDTO, FinancialError, FinancialScope, ListFilter, ListQuery,
        OperationalExpenseDTO, Page, SummaryFilter, SummaryQuery,
    },
    modules::financial::repository::FinancialRepository,
};

pub struct FinancialService(pub FinancialRepository);

impl FinancialService {
    pub(crate) async fn costs(
        &self,
        scope: FinancialScope,
        query: ListQuery,
    ) -> Result<Page<AssetCostDTO>, FinancialError> {
        self.0.costs(scope, list_filter(query)?).await
    }

    pub(crate) async fn rentals(
        &self,
        scope: FinancialScope,
        query: ListQuery,
    ) -> Result<Page<DigisignRentalDTO>, FinancialError> {
        let filter = list_filter(query)?;
        let as_of = filter.as_of;
        let mut page = self.0.rentals(scope, filter).await?;
        for rental in &mut page.items {
            rental.next_billing_date = next_billing_date(
                rental.contract_start,
                rental.contract_end,
                rental.billing_cycle,
                as_of,
            );
        }
        Ok(page)
    }

    pub(crate) async fn create_expense(
        &self,
        scope: FinancialScope,
        mut request: CreateExpenseRequest,
    ) -> Result<OperationalExpenseDTO, FinancialError> {
        request.store_id = request.store_id.as_deref().map(store_code).transpose()?;
        request.currency = request.currency.as_deref().map(currency_code).transpose()?;
        if request.asset_id.is_none() && request.store_id.is_none() {
            return Err(FinancialError::Invalid);
        }
        if !valid_date(request.expense_date) {
            return Err(FinancialError::Invalid);
        }
        request.expense_type = required_text(&request.expense_type, 64)?;
        if request
            .description
            .as_ref()
            .is_some_and(|text| text.chars().count() > 2000 || text.contains('\0'))
        {
            return Err(FinancialError::Invalid);
        }
        let amount = request.amount.decimal().ok_or(FinancialError::Invalid)?;
        self.0.create_expense(scope, request, amount).await
    }

    pub(crate) async fn create_rental(
        &self,
        scope: FinancialScope,
        mut request: CreateRentalRequest,
    ) -> Result<DigisignRentalDTO, FinancialError> {
        request.store_id = store_code(&request.store_id)?;
        request.currency = request.currency.as_deref().map(currency_code).transpose()?;
        request.vendor_name = required_text(&request.vendor_name, 200)?;
        validate_dates(Some(request.contract_start), Some(request.contract_end))?;
        let monthly_fee = request
            .monthly_fee
            .decimal()
            .ok_or(FinancialError::Invalid)?;
        let mut rental = self.0.create_rental(scope, request, monthly_fee).await?;
        rental.next_billing_date = next_billing_date(
            rental.contract_start,
            rental.contract_end,
            rental.billing_cycle,
            Utc::now().date_naive(),
        );
        Ok(rental)
    }

    pub(crate) async fn summary(
        &self,
        scope: FinancialScope,
        query: SummaryQuery,
    ) -> Result<CostSummaryDTO, FinancialError> {
        let (from, to) = budget_period(query.from, query.to, Utc::now().date_naive())?;
        self.0
            .summary(
                scope,
                SummaryFilter {
                    store_id: query.store_id.as_deref().map(store_code).transpose()?,
                    asset_id: query.asset_id,
                    from,
                    to,
                },
            )
            .await
    }
}

fn list_filter(query: ListQuery) -> Result<ListFilter, FinancialError> {
    let page = query.page.unwrap_or(1);
    let page_size = query.page_size.unwrap_or(25);
    let as_of = query.as_of.unwrap_or_else(|| Utc::now().date_naive());
    if page == 0 || !(1..=100).contains(&page_size) || !valid_date(as_of) {
        return Err(FinancialError::Invalid);
    }
    validate_dates(query.from, query.to)?;
    Ok(ListFilter {
        page,
        page_size,
        store_id: query.store_id.as_deref().map(store_code).transpose()?,
        from: query.from,
        to: query.to,
        as_of,
    })
}

fn store_code(code: &str) -> Result<String, FinancialError> {
    let value = code.trim().to_ascii_uppercase();
    let mut bytes = value.bytes();
    if value.len() > 32
        || !bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(FinancialError::Invalid);
    }
    Ok(value)
}

fn currency_code(code: &str) -> Result<String, FinancialError> {
    let value = code.trim().to_ascii_uppercase();
    if value.len() != 3 || !value.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(FinancialError::Invalid);
    }
    Ok(value)
}

fn required_text(value: &str, max: usize) -> Result<String, FinancialError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(FinancialError::Invalid);
    }
    Ok(value.to_owned())
}

fn valid_date(date: NaiveDate) -> bool {
    (1..=9999).contains(&date.year())
}

fn validate_dates(from: Option<NaiveDate>, to: Option<NaiveDate>) -> Result<(), FinancialError> {
    if from.into_iter().chain(to).any(|date| !valid_date(date))
        || from.zip(to).is_some_and(|(start, end)| start > end)
    {
        return Err(FinancialError::Invalid);
    }
    Ok(())
}

fn month_index(date: NaiveDate) -> i32 {
    date.year() * 12 + date.month0() as i32
}

fn budget_period(
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    today: NaiveDate,
) -> Result<(NaiveDate, NaiveDate), FinancialError> {
    validate_dates(from, to)?;
    let start = from.or(to).unwrap_or(today);
    let first = start.with_day(1).ok_or(FinancialError::Invalid)?;
    let last = first
        .checked_add_months(Months::new(1))
        .and_then(|date| date.pred_opt())
        .ok_or(FinancialError::Invalid)?;
    let (from, to) = (from.unwrap_or(first), to.unwrap_or(last));
    if month_index(to) - month_index(from) >= 12 {
        return Err(FinancialError::Invalid);
    }
    Ok((from, to))
}

fn next_billing_date(
    start: NaiveDate,
    end: NaiveDate,
    cycle: BillingCycle,
    as_of: NaiveDate,
) -> Option<NaiveDate> {
    if as_of > end {
        return None;
    }
    let cycle = cycle.months();
    let offset = ((month_index(as_of) - month_index(start)).max(0) as u32 / cycle) * cycle;
    let due = start.checked_add_months(Months::new(offset))?;
    let next = if due < as_of {
        start.checked_add_months(Months::new(offset + cycle))?
    } else {
        due
    };
    (next <= end).then_some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn financial_billing_keeps_end_of_month_anchor() {
        let date = |value: &str| value.parse().unwrap();
        let start = date("2024-01-31");
        let end = date("2024-05-15");
        assert_eq!(
            next_billing_date(start, end, BillingCycle::Monthly, date("2024-02-28")),
            Some(date("2024-02-29"))
        );
        assert_eq!(
            next_billing_date(start, end, BillingCycle::Monthly, date("2024-03-01")),
            Some(date("2024-03-31"))
        );
        assert_eq!(
            next_billing_date(start, end, BillingCycle::Quarterly, date("2024-05-01")),
            None
        );
    }

    #[test]
    fn financial_budget_supports_month_and_year() {
        let date = |value: &str| value.parse().unwrap();
        let today = date("2024-02-20");
        assert_eq!(
            budget_period(None, None, today),
            Ok((date("2024-02-01"), date("2024-02-29")))
        );
        assert!(budget_period(Some(date("2024-01-01")), Some(date("2024-12-31")), today).is_ok());
        assert!(budget_period(Some(date("2024-01-01")), Some(date("2025-01-01")), today).is_err());
    }
}
