use super::PamState;
use crate::{infrastructure::rustfs, middleware::rbac::TenantContext};
use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{stream, StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};
use uuid::Uuid;

const PAGE_SIZE: u32 = 16;
const NEXT_LIMIT: u64 = 999_999_999_999;
const STORAGE_ERROR: StatusCode = StatusCode::BAD_GATEWAY;
const DB_ERROR: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

pub(super) async fn list(
    State(state): State<PamState>,
    Extension(tenant): Extension<TenantContext>,
) -> Result<Response, StatusCode> {
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'id',s.session_id,'title',c.title,'operator',coalesce(e.full_name,u.username),
            'protocol',s.protocol,'started_at',s.started_at,'ended_at',s.ended_at,
            'active',s.is_active AND s.started_at > now()-interval '1 hour',
            'replay_available',s.protocol='SSH' AND NOT s.is_active AND s.recording_file_path IS NOT NULL
              AND $3 AND (s.user_id=$2 OR (actor.is_superadmin AND role.role_code='SUPERADMIN')))
         FROM trx_pam_session s JOIN dat_pam_credential c USING(credential_id)
         JOIN dat_user u ON u.user_id=s.user_id
         LEFT JOIN dat_employee e ON e.user_id=s.user_id
         JOIN dat_user actor ON actor.user_id=$2
         JOIN dat_role role ON role.role_id=$4
         WHERE c.company_id=$1
         ORDER BY (s.is_active AND s.started_at > now()-interval '1 hour') DESC,
                  s.started_at DESC,s.session_id LIMIT 100",
    )
    .bind(tenant.company_id).bind(tenant.user_id).bind(tenant.permissions.can_execute).bind(tenant.role_id)
    .fetch_all(&state.db).await.map_err(|_| DB_ERROR)?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(rows)).into_response())
}

#[derive(Deserialize)]
pub(super) struct Cursor {
    after: Option<u64>,
}

#[derive(Serialize)]
struct Frame {
    sequence: u64,
    kind: String,
    data: Option<String>,
}

#[derive(Serialize)]
struct RecordingPage {
    frames: Vec<Frame>,
    next_after: Option<u64>,
    complete: bool,
}

pub(super) async fn recording(
    State(state): State<PamState>,
    Extension(tenant): Extension<TenantContext>,
    Path(session): Path<Uuid>,
    Query(cursor): Query<Cursor>,
) -> Result<Response, StatusCode> {
    if !tenant.permissions.can_read {
        return Err(StatusCode::FORBIDDEN);
    }
    if cursor.after.is_some_and(|value| value > NEXT_LIMIT) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let row: (bool, Option<String>) = sqlx::query_as(
        "SELECT s.is_active,s.recording_file_path
         FROM trx_pam_session s JOIN dat_pam_credential c USING(credential_id)
         JOIN dat_user actor ON actor.user_id=$3 JOIN dat_role role ON role.role_id=$4
         WHERE s.session_id=$1 AND c.company_id=$2 AND s.protocol='SSH'
           AND (s.user_id=$3 OR (actor.is_superadmin AND role.role_code='SUPERADMIN'))",
    )
    .bind(session)
    .bind(tenant.company_id)
    .bind(tenant.user_id)
    .bind(tenant.role_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| DB_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)?;
    if row.0 {
        return Err(StatusCode::CONFLICT);
    }
    let key = state.key.ok_or(DB_ERROR)?;
    let bucket = std::env::var("RUSTFS_BUCKET").map_err(|_| DB_ERROR)?;
    let prefix = format!("pam/{}/{session}/", tenant.company_id);
    if row.1.as_deref() != Some(&format!("s3://{bucket}/{prefix}")) {
        return Err(StatusCode::NOT_FOUND);
    }
    let page = tokio::time::timeout(Duration::from_secs(12), async {
        let after_key = cursor
            .after
            .map(|sequence| format!("{prefix}{sequence:012}-z"));
        let keys = rustfs::list_frames(&bucket, &prefix, after_key.as_deref(), PAGE_SIZE)
            .await
            .map_err(|_| STORAGE_ERROR)?
            .ok_or(StatusCode::NOT_FOUND)?;
        if keys.is_empty() && cursor.after.is_none() {
            return Err(StatusCode::NOT_FOUND);
        }
        let frames: Vec<Frame> = stream::iter(keys.into_iter().map(|path| {
            let bucket = bucket.clone();
            let prefix = prefix.clone();
            let key = key.clone();
            async move {
                let (sequence, kind) = frame_label(&prefix, &path)?;
                let data = if kind != "in" {
                    let envelope = rustfs::get(&bucket, &path, 96 * 1024)
                        .await
                        .map_err(|_| STORAGE_ERROR)?
                        .ok_or(STORAGE_ERROR)?;
                    let envelope = std::str::from_utf8(&envelope).map_err(|_| STORAGE_ERROR)?;
                    let plain = key.open(envelope, &path).map_err(|_| STORAGE_ERROR)?;
                    STANDARD.decode(&plain).map_err(|_| STORAGE_ERROR)?;
                    if matches!(kind, "out" | "err") {
                        Some(String::from_utf8(plain).map_err(|_| STORAGE_ERROR)?)
                    } else if plain.is_empty() {
                        None
                    } else {
                        return Err(STORAGE_ERROR);
                    }
                } else {
                    None
                };
                Ok::<_, StatusCode>(Frame {
                    sequence,
                    kind: kind.to_owned(),
                    data,
                })
            }
        }))
        .buffered(4)
        .try_collect()
        .await?;
        let mut expected = cursor.after.map_or(0, |sequence| sequence + 1);
        for frame in &frames {
            if frame.sequence != expected {
                return Err(STORAGE_ERROR);
            }
            expected += 1;
        }
        let last = frames.last();
        let complete = last.is_some_and(|frame| frame.kind == "end");
        let next_after = last
            .filter(|frame| {
                frames.len() == PAGE_SIZE as usize
                    && !matches!(frame.kind.as_str(), "end" | "interrupted")
            })
            .map(|frame| frame.sequence);
        Ok::<_, StatusCode>(RecordingPage {
            frames,
            next_after,
            complete,
        })
    })
    .await
    .map_err(|_| STORAGE_ERROR)??;
    sqlx::query(
        "INSERT INTO trx_audit_trail(user_id,company_id,action,resource_name,resource_id)
                VALUES ($1,$2,'READ','pam_recording',$3)",
    )
    .bind(tenant.user_id)
    .bind(tenant.company_id)
    .bind(session.to_string())
    .execute(&state.db)
    .await
    .map_err(|_| DB_ERROR)?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(page)).into_response())
}

fn frame_label<'a>(prefix: &str, path: &'a str) -> Result<(u64, &'a str), StatusCode> {
    let (sequence, kind) = path
        .strip_prefix(prefix)
        .and_then(|name| name.split_once('-'))
        .ok_or(STORAGE_ERROR)?;
    if sequence.len() != 12
        || !sequence.bytes().all(|byte| byte.is_ascii_digit())
        || !matches!(kind, "start" | "in" | "out" | "err" | "end" | "interrupted")
    {
        return Err(STORAGE_ERROR);
    }
    Ok((sequence.parse().map_err(|_| STORAGE_ERROR)?, kind))
}

pub(super) async fn rdp(
    State(state): State<PamState>,
    Extension(tenant): Extension<TenantContext>,
    Path(credential): Path<Uuid>,
) -> Result<Response, StatusCode> {
    let (host, port, username): (String, i32, String) = sqlx::query_as(
        "SELECT host(host_ip),port,username FROM dat_pam_credential
         WHERE credential_id=$1 AND company_id=$2 AND protocol='RDP'",
    )
    .bind(credential)
    .bind(tenant.company_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| DB_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)?;
    let host = host.parse::<IpAddr>().map_err(|_| DB_ERROR)?;
    let port = u16::try_from(port)
        .ok()
        .filter(|port| *port != 0)
        .ok_or(DB_ERROR)?;
    if username.chars().any(char::is_control) {
        return Err(DB_ERROR);
    }
    let address = SocketAddr::new(host, port);
    let config = format!(
        "full address:s:{address}\r\nusername:s:{username}\r\nprompt for credentials:i:1\r\nauthentication level:i:1\r\nenablecredsspsupport:i:1\r\nredirectclipboard:i:0\r\ndrivestoredirect:s:\r\nredirectprinters:i:0\r\n"
    );
    let mut file = vec![0xff, 0xfe];
    file.extend(config.encode_utf16().flat_map(u16::to_le_bytes));
    Ok((
        [
            (header::CONTENT_TYPE, "application/x-rdp"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"omnisight.rdp\"",
            ),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        file,
    )
        .into_response())
}
