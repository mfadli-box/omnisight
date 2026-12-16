use std::sync::Arc;

use axum::{
    body::Body,
    extract::{Path, Query},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use futures_util::stream;
use serde_json::json;
use uuid::Uuid;

use crate::{
    modules::reporting::model::{
        DailySummaryDTO, GenerateReportRequest, MonthlySummaryDTO, ReportError, ReportJobDTO,
        ReportPage, ReportPageQuery, ReportScope, ReportTemplateDTO, SummaryQuery,
    },
    modules::reporting::service::ReportingService,
    presentation::middleware::tenant::TenantContext,
};

impl IntoResponse for ReportError {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_request"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::NotReady => (StatusCode::CONFLICT, "report_not_ready"),
            Self::Unavailable | Self::TooManyRows => {
                (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable")
            }
        };
        (status, Json(json!({ "error": error }))).into_response()
    }
}

fn scope(tenant: TenantContext) -> ReportScope {
    ReportScope {
        company_id: tenant.company_id,
        user_id: tenant.user_id,
    }
}

pub(crate) async fn templates(
    Extension(service): Extension<Arc<ReportingService>>,
    Extension(tenant): Extension<TenantContext>,
) -> Result<Json<Vec<ReportTemplateDTO>>, ReportError> {
    Ok(Json(service.templates(scope(tenant)).await?))
}

pub(crate) async fn generate(
    Extension(service): Extension<Arc<ReportingService>>,
    Extension(tenant): Extension<TenantContext>,
    Json(input): Json<GenerateReportRequest>,
) -> Result<(StatusCode, Json<ReportJobDTO>), ReportError> {
    Ok((
        StatusCode::ACCEPTED,
        Json(service.enqueue(scope(tenant), input).await?),
    ))
}

pub(crate) async fn jobs(
    Extension(service): Extension<Arc<ReportingService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<ReportPageQuery>,
) -> Result<Json<ReportPage>, ReportError> {
    Ok(Json(service.jobs(scope(tenant), query).await?))
}

pub(crate) async fn job(
    Extension(service): Extension<Arc<ReportingService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<Json<ReportJobDTO>, ReportError> {
    Ok(Json(service.job(scope(tenant), id).await?))
}

pub(crate) async fn daily(
    Extension(service): Extension<Arc<ReportingService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<SummaryQuery>,
) -> Result<Json<Vec<DailySummaryDTO>>, ReportError> {
    Ok(Json(service.daily(scope(tenant), query).await?))
}

pub(crate) async fn monthly(
    Extension(service): Extension<Arc<ReportingService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<SummaryQuery>,
) -> Result<Json<Vec<MonthlySummaryDTO>>, ReportError> {
    Ok(Json(service.monthly(scope(tenant), query).await?))
}

pub(crate) async fn download(
    Extension(service): Extension<Arc<ReportingService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<Response, ReportError> {
    let download = service.download(scope(tenant), id).await?;
    let stream = stream::try_unfold(download.stream, |mut stream| async move {
        stream
            .try_next()
            .await
            .map(|chunk| chunk.map(|chunk| (chunk, stream)))
    });
    let disposition = HeaderValue::from_str(&format!(
        "attachment; filename=\"report-{id}.{}\"",
        download.format.extension()
    ))
    .map_err(|_| ReportError::Unavailable)?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static(download.format.mime()),
            ),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CONTENT_LENGTH, HeaderValue::from(download.size)),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}
