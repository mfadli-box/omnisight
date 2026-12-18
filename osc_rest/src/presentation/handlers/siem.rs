use std::{net::IpAddr, sync::Arc};

use axum::{
    extract::{Path, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::Deserialize;
use serde_json::json;

use crate::{
    application::use_cases::siem::{SiemError, SiemService},
    domain::entities::siem::{
        BanIpRequest, BannedIpDTO, Page, SecurityEventDTO, SiemSummaryDTO, UnbanIpRequest,
    },
    presentation::middleware::tenant::TenantContext,
};

impl IntoResponse for SiemError {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::Invalid => (StatusCode::BAD_REQUEST, "invalid_request"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Capacity => (StatusCode::CONFLICT, "jail_capacity_reached"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
        };
        (status, Json(json!({ "error": error }))).into_response()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListQuery {
    page: Option<u32>,
    page_size: Option<u32>,
}

impl ListQuery {
    fn pagination(self) -> Result<(u32, u32), SiemError> {
        let page = self.page.unwrap_or(1);
        let size = self.page_size.unwrap_or(25);
        if page == 0 || !(1..=100).contains(&size) {
            return Err(SiemError::Invalid);
        }
        Ok((page, size))
    }
}

pub(crate) async fn events(
    Extension(service): Extension<Arc<SiemService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Page<SecurityEventDTO>>, SiemError> {
    let (page, size) = query.pagination()?;
    Ok(Json(
        service
            .repository
            .events(tenant.company_id, page, size)
            .await?,
    ))
}

pub(crate) async fn bans(
    Extension(service): Extension<Arc<SiemService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Page<BannedIpDTO>>, SiemError> {
    let (page, size) = query.pagination()?;
    Ok(Json(
        service
            .repository
            .bans(tenant.company_id, page, size)
            .await?,
    ))
}

pub(crate) async fn summary(
    Extension(service): Extension<Arc<SiemService>>,
    Extension(tenant): Extension<TenantContext>,
) -> Result<Json<SiemSummaryDTO>, SiemError> {
    Ok(Json(service.repository.summary(tenant.company_id).await?))
}

pub(crate) async fn ban(
    Extension(service): Extension<Arc<SiemService>>,
    Extension(tenant): Extension<TenantContext>,
    Json(request): Json<BanIpRequest>,
) -> Result<(StatusCode, Json<BannedIpDTO>), SiemError> {
    let ban = service.ban(tenant.company_id, request).await?;
    Ok((StatusCode::ACCEPTED, Json(ban)))
}

pub(crate) async fn unban(
    Extension(service): Extension<Arc<SiemService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(ip_address): Path<IpAddr>,
) -> Result<StatusCode, SiemError> {
    service
        .unban(tenant.company_id, UnbanIpRequest { ip_address })
        .await?;
    Ok(StatusCode::ACCEPTED)
}

pub(crate) async fn archives(
    Extension(service): Extension<Arc<SiemService>>,
    Extension(tenant): Extension<TenantContext>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Page<serde_json::Value>>, SiemError> {
    let (page, size) = query.pagination()?;
    Ok(Json(
        service
            .repository
            .archives(tenant.company_id, page, size)
            .await?,
    ))
}
pub(crate) async fn download_archive(
    Extension(service): Extension<Arc<SiemService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<uuid::Uuid>,
) -> Result<Response, SiemError> {
    let bytes = service.download_archive(tenant.company_id, id).await?;
    Ok((
        [
            (
                "content-type",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
            ),
            (
                "content-disposition",
                format!("attachment; filename=blacklist-{id}.xlsx"),
            ),
        ],
        bytes,
    )
        .into_response())
}
pub(crate) async fn delete_archive(
    Extension(service): Extension<Arc<SiemService>>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<uuid::Uuid>,
) -> Result<StatusCode, SiemError> {
    service
        .delete_archive(tenant.company_id, id, tenant.user_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
