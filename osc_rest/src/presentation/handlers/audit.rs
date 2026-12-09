use std::sync::Arc;

use axum::{
    extract::{
        rejection::{PathRejection, QueryRejection},
        Path, Query,
    },
    Extension, Json,
};
use uuid::Uuid;

use crate::{
    application::use_cases::audit::AuditService,
    domain::{
        entities::{
            audit::{AuditDetail, AuditPage, AuditQueryParam},
            rbac::RbacError,
        },
        AuthSession,
    },
};

pub(crate) async fn list(
    Extension(service): Extension<Arc<AuditService>>,
    Extension(actor): Extension<AuthSession>,
    query: Result<Query<AuditQueryParam>, QueryRejection>,
) -> Result<Json<AuditPage>, RbacError> {
    let Query(query) = query.map_err(|_| RbacError::Invalid)?;
    service.list(actor, query).await.map(Json)
}

pub(crate) async fn detail(
    Extension(service): Extension<Arc<AuditService>>,
    Extension(actor): Extension<AuthSession>,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<AuditDetail>, RbacError> {
    let Path(id) = path.map_err(|_| RbacError::Invalid)?;
    service.detail(actor, id).await.map(Json)
}
