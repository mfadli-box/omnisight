use std::{collections::HashSet, sync::Arc, time::Duration};

use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::Value;
use tokio::{
    task::JoinSet,
    time::{interval, MissedTickBehavior},
};
use uuid::Uuid;

use crate::domain::entities::alert::{
    AlertError, AlertPage, AlertRuleDTO, ChannelType, CreateAlertRuleRequest,
    CreateNotificationChannelRequest, Event, IncidentDTO, NotificationChannelDTO,
    WebhookPayloadDTO,
};

#[derive(Clone, Copy)]
pub enum AlertResource {
    Rule,
    Channel,
}

pub struct Sample {
    pub at: DateTime<Utc>,
    pub payload: Value,
}

pub struct EvaluationRule {
    pub rule: AlertRuleDTO,
    pub last_sample_at: Option<DateTime<Utc>>,
    pub violating_since: Option<DateTime<Utc>>,
    pub open_incident: Option<Uuid>,
}

pub struct Evaluation {
    pub violating_since: Option<DateTime<Utc>>,
    pub transition: Option<(Event, f64)>,
}

pub type EvaluateSample =
    for<'rule, 'sample> fn(&'rule EvaluationRule, &'sample Sample) -> Option<Evaluation>;

pub struct Delivery {
    pub id: Uuid,
    pub company: Uuid,
    pub channel: Uuid,
    pub kind: ChannelType,
    pub sealed: Vec<u8>,
    pub is_active: bool,
    pub payload: WebhookPayloadDTO,
    pub attempt: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch {
    Delivered,
    Retry { after_sec: i32 },
    Failed,
}

#[async_trait]
pub trait AlertStore: Send + Sync {
    async fn rules(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> Result<AlertPage<AlertRuleDTO>, AlertError>;
    async fn create_rule(
        &self,
        company: Uuid,
        rule: CreateAlertRuleRequest,
    ) -> Result<AlertRuleDTO, AlertError>;
    async fn incidents(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> Result<AlertPage<IncidentDTO>, AlertError>;
    async fn acknowledge(&self, company: Uuid, incident: Uuid) -> Result<IncidentDTO, AlertError>;
    async fn channels(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> Result<AlertPage<NotificationChannelDTO>, AlertError>;
    async fn create_channel(
        &self,
        channel: NotificationChannelDTO,
        sealed: &[u8],
    ) -> Result<NotificationChannelDTO, AlertError>;
    async fn set_active(
        &self,
        company: Uuid,
        actor: Uuid,
        kind: AlertResource,
        id: Uuid,
        active: bool,
    ) -> Result<(), AlertError>;
    async fn evaluation_companies(&self) -> Result<Vec<Uuid>, AlertError>;
    async fn process(&self, company: Uuid, evaluate: EvaluateSample) -> Result<(), AlertError>;
    async fn delivery_companies(&self) -> Result<Vec<Uuid>, AlertError>;
    async fn claim(&self, company: Uuid) -> Result<Option<Delivery>, AlertError>;
    async fn finish(
        &self,
        delivery: &Delivery,
        outcome: Option<&str>,
        retry_sec: i32,
    ) -> Result<(), AlertError>;
    async fn prune_deliveries(&self) -> Result<(), AlertError>;
}

#[async_trait]
pub trait AlertConnector: Send + Sync {
    fn configured(&self) -> bool;
    fn seal(
        &self,
        company: Uuid,
        channel: Uuid,
        kind: ChannelType,
        config: Value,
    ) -> Result<Vec<u8>, AlertError>;
    async fn send(&self, delivery: &Delivery) -> Dispatch;
}

pub struct AlertService {
    repository: Arc<dyn AlertStore>,
    connector: Arc<dyn AlertConnector>,
}

impl AlertService {
    pub fn new(
        repository: impl AlertStore + 'static,
        connector: impl AlertConnector + 'static,
    ) -> Self {
        Self {
            repository: Arc::new(repository),
            connector: Arc::new(connector),
        }
    }

    pub(crate) async fn rules(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> Result<AlertPage<AlertRuleDTO>, AlertError> {
        self.repository.rules(company, page, size).await
    }

    pub(crate) async fn create_rule(
        &self,
        company: Uuid,
        rule: CreateAlertRuleRequest,
    ) -> Result<AlertRuleDTO, AlertError> {
        if !rule.is_valid() {
            return Err(AlertError::Invalid);
        }
        self.repository.create_rule(company, rule).await
    }

    pub(crate) async fn incidents(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> Result<AlertPage<IncidentDTO>, AlertError> {
        self.repository.incidents(company, page, size).await
    }

    pub(crate) async fn acknowledge(
        &self,
        company: Uuid,
        incident: Uuid,
    ) -> Result<IncidentDTO, AlertError> {
        self.repository.acknowledge(company, incident).await
    }

    pub(crate) async fn channels(
        &self,
        company: Uuid,
        page: u32,
        size: u32,
    ) -> Result<AlertPage<NotificationChannelDTO>, AlertError> {
        self.repository.channels(company, page, size).await
    }

    pub(crate) async fn create_channel(
        &self,
        company: Uuid,
        request: CreateNotificationChannelRequest,
    ) -> Result<NotificationChannelDTO, AlertError> {
        let id = Uuid::new_v4();
        let encrypted = self
            .connector
            .seal(company, id, request.kind, request.config)?;
        let channel = NotificationChannelDTO {
            channel_id: id,
            company_id: company,
            kind: request.kind.as_str().to_owned(),
            is_active: request.is_active.unwrap_or(true),
        };
        self.repository.create_channel(channel, &encrypted).await
    }

    pub(crate) async fn set_active(
        &self,
        company: Uuid,
        actor: Uuid,
        kind: AlertResource,
        id: Uuid,
        active: bool,
    ) -> Result<(), AlertError> {
        self.repository
            .set_active(company, actor, kind, id, active)
            .await
    }

    pub async fn run(self: Arc<Self>) {
        tokio::join!(
            self.evaluation_loop(),
            self.delivery_loop(),
            self.cleanup_loop()
        );
    }

    async fn evaluation_loop(&self) {
        let mut ticker = interval(Duration::from_millis(250));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let companies = match self.repository.evaluation_companies().await {
                Ok(companies) => companies,
                Err(_) => {
                    tracing::warn!("alert evaluation queue unavailable");
                    // Beri waktu pemulihan jika database sedang bermasalah.
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }
            };
            for company in companies {
                if self.repository.process(company, evaluate).await.is_err() {
                    tracing::warn!(%company, "alert evaluation transaction failed");
                }
            }
        }
    }

    async fn delivery_loop(self: &Arc<Self>) {
        if !self.connector.configured() {
            return;
        }
        let mut ticker = interval(Duration::from_millis(250));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut jobs = JoinSet::new();
        let mut busy = HashSet::new();
        loop {
            tokio::select! {
                Some(result) = jobs.join_next_with_id(), if !jobs.is_empty() => {
                    match result {
                        Ok((id, ())) => busy.retain(|&(_, job)| id != job),
                        Err(error) => {
                            busy.retain(|&(_, job)| error.id() != job);
                            tracing::warn!("alert delivery task terminated");
                        }
                    }
                }
                _ = ticker.tick(), if jobs.len() < 16 => {
                    let companies = match self.repository.delivery_companies().await {
                        Ok(companies) => companies,
                        Err(_) => {
                            tracing::warn!("alert delivery queue unavailable");
                            tokio::time::sleep(Duration::from_secs(5)).await;
                            continue;
                        }
                    };
                    for company in companies {
                        if jobs.len() >= 16 {
                            break;
                        }
                        if busy.iter().any(|&(tenant, _)| tenant == company) {
                            continue;
                        }
                        let service = self.clone();
                        let job = jobs.spawn(async move { service.deliver(company).await });
                        busy.insert((company, job.id()));
                    }
                }
            }
        }
    }

    async fn deliver(&self, company: Uuid) {
        let delivery = match self.repository.claim(company).await {
            Ok(Some(delivery)) => delivery,
            Ok(None) => return,
            Err(_) => {
                tracing::warn!(%company, "alert delivery claim failed");
                return;
            }
        };
        let dispatch = self.connector.send(&delivery).await;
        if self.finish(&delivery, dispatch).await.is_err() {
            tracing::warn!(%company, delivery_id = %delivery.id, "alert delivery result could not be saved");
        }
    }

    async fn finish(&self, delivery: &Delivery, dispatch: Dispatch) -> Result<(), AlertError> {
        let (outcome, delay) = delivery_result(delivery.attempt, dispatch);
        if outcome == Some("failed") {
            tracing::warn!(company = %delivery.company, delivery_id = %delivery.id,
                attempts = delivery.attempt, "alert notification failed");
        }
        self.repository.finish(delivery, outcome, delay).await
    }

    async fn cleanup_loop(&self) {
        let mut ticker = interval(Duration::from_secs(60));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if self.repository.prune_deliveries().await.is_err() {
                tracing::warn!("alert delivery retention failed");
            }
        }
    }
}

fn delivery_result(attempt: i32, dispatch: Dispatch) -> (Option<&'static str>, i32) {
    match dispatch {
        Dispatch::Delivered => (Some("delivered"), 0),
        Dispatch::Retry { after_sec } if attempt < 3 => (None, after_sec.max(1 << (attempt - 1))),
        Dispatch::Retry { .. } | Dispatch::Failed => (Some("failed"), 0),
    }
}

fn evaluate(state: &EvaluationRule, sample: &Sample) -> Option<Evaluation> {
    if state.last_sample_at.is_some_and(|last| sample.at <= last) {
        return None;
    }
    let rule = &state.rule;
    let Some(observed) = value(&sample.payload, &rule.metric_type) else {
        return Some(Evaluation {
            violating_since: None,
            transition: None,
        });
    };
    let threshold = rule.threshold_value;
    let violated = match rule.condition.as_str() {
        "lt" => observed < threshold,
        "lte" => observed <= threshold,
        "gt" => observed > threshold,
        "gte" => observed >= threshold,
        "eq" => observed == threshold,
        "ne" => observed != threshold,
        _ => return None,
    };
    if !violated {
        return Some(Evaluation {
            violating_since: None,
            transition: state.open_incident.map(|_| (Event::Resolved, observed)),
        });
    }

    let max_gap = TimeDelta::seconds(i64::from(rule.max_sample_gap_sec));
    let since = if state
        .last_sample_at
        .is_some_and(|last| sample.at - last <= max_gap)
    {
        state.violating_since.unwrap_or(sample.at)
    } else {
        sample.at
    };
    let duration_met = sample.at - since >= TimeDelta::seconds(i64::from(rule.duration_sec));
    Some(Evaluation {
        violating_since: Some(since),
        transition: (duration_met && state.open_incident.is_none())
            .then_some((Event::Triggered, observed)),
    })
}

fn value(payload: &Value, metric: &str) -> Option<f64> {
    match metric {
        "is_up" => payload["is_up"].as_bool().map(|up| u8::from(up) as f64),
        "response_time_ms" | "status_code" => payload[metric].as_u64().map(|n| n as f64),
        "cpu_percent" => payload[metric]
            .as_f64()
            .filter(|n| (0.0..=100.0).contains(n)),
        "memory_percent" => percent(payload, "memory_used_bytes", "memory_total_bytes"),
        "disk_percent" => percent(payload, "disk_used_bytes", "disk_total_bytes"),
        "network_bytes_sent" => traffic(payload, "bytes_sent"),
        "network_bytes_received" => traffic(payload, "bytes_received"),
        _ => None,
    }
}

fn percent(payload: &Value, used: &str, total: &str) -> Option<f64> {
    let used = payload[used].as_u64()?;
    let total = payload[total].as_u64()?;
    (total > 0 && used <= total).then(|| 100.0 * used as f64 / total as f64)
}

fn traffic(payload: &Value, key: &str) -> Option<f64> {
    payload["interfaces"]
        .as_array()?
        .iter()
        .filter(|interface| interface["loopback"].as_bool() != Some(true))
        .filter_map(|interface| interface[key].as_u64().map(|n| n as f64))
        .reduce(|total, bytes| total + bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_rule_tracks_duration_gaps_missing_and_out_of_order_samples() {
        let start = chrono::Utc::now();
        let mut state = EvaluationRule {
            rule: AlertRuleDTO {
                rule_id: Uuid::new_v4(),
                company_id: Uuid::new_v4(),
                monitor_id: None,
                agent_id: Some("node1".into()),
                metric_type: "cpu_percent".into(),
                condition: "gte".into(),
                threshold_value: 80.0,
                duration_sec: 10,
                max_sample_gap_sec: 7,
                is_active: true,
            },
            last_sample_at: None,
            violating_since: None,
            open_incident: None,
        };
        let sample = |offset, value| Sample {
            at: start + TimeDelta::seconds(offset),
            payload: serde_json::json!({ "cpu_percent": value }),
        };
        for (offset, began) in [(0, 0), (9, 9), (14, 9)] {
            let sample = sample(offset, 80);
            let result = evaluate(&state, &sample).unwrap();
            assert_eq!(
                result.violating_since,
                Some(start + TimeDelta::seconds(began))
            );
            assert!(result.transition.is_none());
            state.last_sample_at = Some(sample.at);
            state.violating_since = result.violating_since;
        }
        assert!(matches!(
            evaluate(&state, &sample(19, 90)).unwrap().transition,
            Some((Event::Triggered, 90.0))
        ));
        state.open_incident = Some(Uuid::new_v4());
        assert!(evaluate(&state, &sample(13, 20)).is_none());
        assert!(evaluate(
            &state,
            &Sample {
                at: start + TimeDelta::seconds(20),
                payload: Value::Null
            }
        )
        .unwrap()
        .transition
        .is_none());
        assert!(matches!(
            evaluate(&state, &sample(20, 79)).unwrap().transition,
            Some((Event::Resolved, 79.0))
        ));
    }

    #[test]
    fn alert_delivery_stops_after_three_attempts_and_honors_provider_delay() {
        assert_eq!(
            delivery_result(1, Dispatch::Retry { after_sec: 0 }),
            (None, 1)
        );
        assert_eq!(
            delivery_result(2, Dispatch::Retry { after_sec: 0 }),
            (None, 2)
        );
        assert_eq!(
            delivery_result(2, Dispatch::Retry { after_sec: 15 }),
            (None, 15)
        );
        assert_eq!(
            delivery_result(3, Dispatch::Retry { after_sec: 0 }),
            (Some("failed"), 0)
        );
        assert_eq!(delivery_result(1, Dispatch::Failed), (Some("failed"), 0));
    }
}
