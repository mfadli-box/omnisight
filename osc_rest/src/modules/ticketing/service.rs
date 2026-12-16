use std::time::Duration;

use tokio::time::{interval, MissedTickBehavior};
use uuid::Uuid;

use crate::{
    modules::ticketing::model::{
        AddCommentRequest, CreateTicketRequest, TicketCommentDTO, TicketDTO, TicketError,
        TicketListQuery, TicketPage, TicketPriority, TicketScope, UpdateTicketStatusRequest,
    },
    modules::ticketing::repository::TicketingRepository,
};

pub struct TicketingService(pub TicketingRepository);

impl TicketingService {
    pub(crate) async fn list(
        &self,
        scope: TicketScope,
        mut query: TicketListQuery,
    ) -> Result<TicketPage, TicketError> {
        if query.page == 0 || !(1..=100).contains(&query.page_size) {
            return Err(TicketError::Invalid);
        }
        query.store_id = query.store_id.map(store_code).transpose()?;
        self.0.list(scope, query).await
    }

    pub(crate) async fn create(
        &self,
        scope: TicketScope,
        mut input: CreateTicketRequest,
    ) -> Result<TicketDTO, TicketError> {
        input.store_id = input.store_id.map(store_code).transpose()?;
        input.title = required_text(input.title, 200)?;
        input.description = required_text(input.description, 8000)?;
        let default_targets = match input.priority {
            TicketPriority::Low => (480, 2880),
            TicketPriority::Medium => (240, 1440),
            TicketPriority::High => (60, 480),
            TicketPriority::Critical => (15, 120),
        };
        self.0.create(scope, input, default_targets).await
    }

    pub(crate) async fn update_status(
        &self,
        scope: TicketScope,
        ticket_id: Uuid,
        input: UpdateTicketStatusRequest,
    ) -> Result<TicketDTO, TicketError> {
        self.0.update_status(scope, ticket_id, input).await
    }

    pub(crate) async fn add_comment(
        &self,
        scope: TicketScope,
        ticket_id: Uuid,
        mut input: AddCommentRequest,
    ) -> Result<TicketCommentDTO, TicketError> {
        input.comment_text = required_text(input.comment_text, 4000)?;
        self.0.add_comment(scope, ticket_id, input).await
    }

    pub async fn run_sla_worker(&self) {
        let mut ticks = interval(Duration::from_secs(5));
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            if let Err(error) = self.0.mark_sla_breaches().await {
                let sqlstate = error.as_database_error().and_then(|error| error.code());
                tracing::error!(?sqlstate, "TC01 SLA breach batch failed");
            }
        }
    }
}

fn required_text(value: String, max_chars: usize) -> Result<String, TicketError> {
    let text = value.trim();
    if text.is_empty() || text.chars().count() > max_chars || text.contains('\0') {
        return Err(TicketError::Invalid);
    }
    Ok(text.to_owned())
}

fn store_code(value: String) -> Result<String, TicketError> {
    let value = value.trim().to_ascii_uppercase();
    let mut bytes = value.bytes();
    if value.len() > 32
        || !bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(TicketError::Invalid);
    }
    Ok(value)
}
