use std::{
    collections::BTreeSet,
    future::Future,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use uuid::Uuid;

use crate::domain::{
    entities::{
        audit::{AuditDetail, AuditLogDTO, AuditPage, AuditQueryParam, JsonDiffDTO},
        rbac::RbacError,
    },
    AuthSession,
};

pub struct AuditFilter {
    pub user_id: Option<Uuid>,
    pub action_type: Option<String>,
    pub module_code: Option<String>,
    pub start: Option<DateTime<Utc>>,
    pub end: Option<DateTime<Utc>>,
    pub page: u32,
    pub limit: u32,
}

#[async_trait]
pub trait AuditStore: Send + Sync {
    async fn list(&self, company_id: Uuid, filter: AuditFilter) -> Result<AuditPage, RbacError>;
    async fn detail(&self, company_id: Uuid, id: Uuid) -> Result<Option<AuditLogDTO>, RbacError>;
}

pub struct AuditService(pub Arc<dyn AuditStore>);

impl AuditService {
    pub async fn list(
        &self,
        actor: AuthSession,
        query: AuditQueryParam,
    ) -> Result<AuditPage, RbacError> {
        if query
            .company_id
            .is_some_and(|company| company != actor.company_id)
        {
            return Err(RbacError::Forbidden);
        }
        if !(1..=10_000).contains(&query.page) || !(1..=100).contains(&query.limit) {
            return Err(RbacError::Invalid);
        }
        let start = query
            .start_date
            .as_deref()
            .map(|date| parse_bound(date, false))
            .transpose()?;
        let end = query
            .end_date
            .as_deref()
            .map(|date| parse_bound(date, true))
            .transpose()?;
        if start.zip(end).is_some_and(|(start, end)| start >= end) {
            return Err(RbacError::Invalid);
        }
        self.0
            .list(
                actor.company_id,
                AuditFilter {
                    user_id: query.user_id,
                    module_code: filter_code(query.module_code)?,
                    action_type: filter_code(query.action_type)?,
                    start,
                    end,
                    page: query.page,
                    limit: query.limit,
                },
            )
            .await
    }

    pub async fn detail(&self, actor: AuthSession, id: Uuid) -> Result<AuditDetail, RbacError> {
        let log = self
            .0
            .detail(actor.company_id, id)
            .await?
            .ok_or(RbacError::NotFound)?;
        let diff = json_delta(log.old_state.as_ref(), log.new_state.as_ref());
        Ok(AuditDetail { log, diff })
    }
}

fn filter_code(code: Option<String>) -> Result<Option<String>, RbacError> {
    code.map(|code| {
        let code = code.trim();
        if code.is_empty()
            || code.len() > 32
            || !code
                .bytes()
                .all(|part| part.is_ascii_alphanumeric() || part == b'_')
        {
            return Err(RbacError::Invalid);
        }
        Ok(code.to_ascii_uppercase())
    })
    .transpose()
}

fn parse_bound(input: &str, end: bool) -> Result<DateTime<Utc>, RbacError> {
    if let Ok(timestamp) = DateTime::parse_from_rfc3339(input) {
        return Ok(timestamp.to_utc());
    }
    let date = NaiveDate::parse_from_str(input, "%Y-%m-%d").map_err(|_| RbacError::Invalid)?;
    let date = if end {
        date.succ_opt().ok_or(RbacError::Invalid)?
    } else {
        date
    };
    Ok(date
        .and_hms_opt(0, 0, 0)
        .ok_or(RbacError::Invalid)?
        .and_utc())
}

pub fn json_delta(old: Option<&Value>, new: Option<&Value>) -> Vec<JsonDiffDTO> {
    let mut changes = Vec::new();
    collect_delta("", old, new, &mut changes);
    changes
}

fn collect_delta(
    path: &str,
    old: Option<&Value>,
    new: Option<&Value>,
    changes: &mut Vec<JsonDiffDTO>,
) {
    if old == new {
        return;
    }
    if let (Some(Value::Object(old)), Some(Value::Object(new))) = (old, new) {
        for key in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
            let field = key.replace('~', "~0").replace('/', "~1");
            collect_delta(
                &format!("{path}/{field}"),
                old.get(key),
                new.get(key),
                changes,
            );
        }
        return;
    }
    changes.push(JsonDiffDTO {
        path: path.to_owned(),
        old_value: old.cloned(),
        new_value: new.cloned(),
    });
}

pub(crate) struct AuditChange {
    pub resource_id: String,
    pub old_state: Option<Value>,
    pub new_state: Option<Value>,
}

#[derive(Default)]
pub(crate) struct AuditCapture {
    pub actor: Option<(Uuid, Option<Uuid>)>,
    pub change: Option<AuditChange>,
}

tokio::task_local! {
    static CAPTURE: Arc<Mutex<AuditCapture>>;
}

pub(crate) async fn capture<T>(run: impl Future<Output = T>) -> (T, AuditCapture) {
    let state = Arc::new(Mutex::new(AuditCapture::default()));
    let output = CAPTURE.scope(state.clone(), run).await;
    let captured = std::mem::take(&mut *state.lock().expect("audit capture lock"));
    (output, captured)
}

pub(crate) fn propagate_capture<T>(run: impl Future<Output = T>) -> impl Future<Output = T> {
    let state = CAPTURE.try_with(Arc::clone).ok();
    async move {
        match state {
            Some(state) => CAPTURE.scope(state, run).await,
            None => run.await,
        }
    }
}

pub(crate) fn identify(company_id: Uuid, user_id: Option<Uuid>) {
    let _ = CAPTURE.try_with(|state| {
        state.lock().expect("audit capture lock").actor = Some((company_id, user_id))
    });
}

pub(crate) fn is_capturing() -> bool {
    CAPTURE.try_with(|_| ()).is_ok()
}

pub(crate) fn record_change(
    resource_id: impl ToString,
    old_state: Option<Value>,
    new_state: Option<Value>,
) {
    let _ = CAPTURE.try_with(|state| {
        state.lock().expect("audit capture lock").change = Some(AuditChange {
            resource_id: resource_id.to_string(),
            old_state,
            new_state,
        });
    });
}
