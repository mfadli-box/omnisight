use std::sync::Arc;

use axum::{
    extract::Query,
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::json;

use crate::{
    modules::financial::model::{
        AssetCostDTO, CostSummaryDTO, CreateExpenseRequest, CreateRentalRequest, DigisignRentalDTO,
        FinancialError, FinancialScope, ListQuery, OperationalExpenseDTO, Page, SummaryQuery,
    },
    modules::financial::service::FinancialService,
    presentation::middleware::tenant::TenantContext,
};

impl IntoResponse for FinancialError {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_request"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict => (StatusCode::CONFLICT, "conflict"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
        };
        (status, Json(json!({ "error": code }))).into_response()
    }
}

fn scope(tenant: TenantContext) -> FinancialScope {
    FinancialScope {
        company_id: tenant.company_id,
        user_id: tenant.user_id,
    }
}

pub(crate) async fn costs(
    Extension(service): Extension<Arc<FinancialService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Page<AssetCostDTO>>, FinancialError> {
    Ok(Json(service.costs(scope(tenant), query).await?))
}

pub(crate) async fn rentals(
    Extension(service): Extension<Arc<FinancialService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Page<DigisignRentalDTO>>, FinancialError> {
    Ok(Json(service.rentals(scope(tenant), query).await?))
}

pub(crate) async fn create_rental(
    Extension(service): Extension<Arc<FinancialService>>,
    Extension(tenant): Extension<TenantContext>,
    Json(request): Json<CreateRentalRequest>,
) -> Result<(StatusCode, Json<DigisignRentalDTO>), FinancialError> {
    let rental = service.create_rental(scope(tenant), request).await?;
    Ok((StatusCode::CREATED, Json(rental)))
}

pub(crate) async fn create_expense(
    Extension(service): Extension<Arc<FinancialService>>,
    Extension(tenant): Extension<TenantContext>,
    Json(request): Json<CreateExpenseRequest>,
) -> Result<(StatusCode, Json<OperationalExpenseDTO>), FinancialError> {
    let expense = service.create_expense(scope(tenant), request).await?;
    Ok((StatusCode::CREATED, Json(expense)))
}

pub(crate) async fn summary(
    Extension(service): Extension<Arc<FinancialService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<SummaryQuery>,
) -> Result<Json<CostSummaryDTO>, FinancialError> {
    Ok(Json(service.summary(scope(tenant), query).await?))
}
