use axum::{
    body::Body,
    extract::{Path, Query},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use futures_util::stream;
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    domain::{
        entities::{
            pam::PamError,
            pam_recording::{CommandPage, PlaybackStreamResponse, RecordingType},
        },
        AuthSession,
    },
    infrastructure::connectors::pam_recording_store::ObjectIdentity,
    presentation::middleware::tenant::TenantContext,
};

use super::pam::PamState;

async fn is_auditor(state: &PamState, actor: AuthSession) -> Result<bool, PamError> {
    state
        .rbac
        .store
        .is_platform_admin(actor)
        .await
        .map_err(|_| PamError::Unavailable)
}

pub(crate) async fn playback(
    Extension(state): Extension<PamState>,
    Extension(actor): Extension<AuthSession>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<Response, PamError> {
    let admin = is_auditor(&state, actor).await?;
    let stored = state
        .service
        .audit
        .recording(tenant.company_id, id, tenant.user_id, admin)
        .await?;
    let format =
        RecordingType::parse(&stored.metadata.recording_type).ok_or(PamError::Unavailable)?;
    let response = PlaybackStreamResponse {
        metadata: stored.metadata,
        content_type: format.media_type(),
    };
    let reader = state
        .service
        .recordings
        .as_ref()
        .ok_or(PamError::Unavailable)?
        .open_verified(
            ObjectIdentity {
                company: tenant.company_id,
                session: id,
                recording: response.metadata.recording_id,
            },
            response.metadata.file_size_bytes,
            stored.encrypted_bytes,
        )
        .await
        .map_err(|_| PamError::Unavailable)?;
    let body = Body::from_stream(stream::try_unfold(reader, |mut reader| async move {
        Ok::<_, std::io::Error>(reader.next().await?.map(|bytes| (bytes, reader)))
    }));
    Ok((
        [
            (header::CONTENT_TYPE, response.content_type.to_owned()),
            (
                header::CONTENT_LENGTH,
                response.metadata.file_size_bytes.to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"{}.{}\"",
                    response.metadata.recording_id,
                    format.extension()
                ),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        [(
            "x-pam-recording-complete",
            if response.metadata.is_complete {
                "true"
            } else {
                "false"
            },
        )],
        body,
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommandsQuery {
    page: Option<u32>,
    page_size: Option<u32>,
}

pub(crate) async fn commands(
    Extension(state): Extension<PamState>,
    Extension(actor): Extension<AuthSession>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
    Query(query): Query<CommandsQuery>,
) -> Result<Json<CommandPage>, PamError> {
    let page = query.page.unwrap_or(1);
    let page_size = query.page_size.unwrap_or(25);
    if page == 0 || !(1..=100).contains(&page_size) {
        return Err(PamError::Invalid);
    }
    let admin = is_auditor(&state, actor).await?;
    Ok(Json(
        state
            .service
            .audit
            .commands(
                tenant.company_id,
                id,
                tenant.user_id,
                admin,
                page,
                page_size,
            )
            .await?,
    ))
}

pub(crate) async fn terminate(
    Extension(state): Extension<PamState>,
    Extension(tenant): Extension<TenantContext>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, PamError> {
    let owner = state
        .service
        .audit
        .termination_owner(tenant.company_id, id)
        .await?;
    state
        .service
        .terminate(tenant.company_id, owner, id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
