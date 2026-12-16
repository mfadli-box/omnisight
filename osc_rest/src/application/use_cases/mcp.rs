use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::domain::{entities::mcp::*, AuthSession};

pub const HEALTH_TOOL: &str = "health_check";
const DEADLINE: Duration = Duration::from_secs(10);

pub struct NewTool {
    pub id: Uuid,
    pub endpoint: String,
    pub auth_type: AuthType,
    pub credential: Option<Vec<u8>>,
    pub rate_limit: i32,
}

pub struct Invocation {
    pub log_id: Uuid,
    pub endpoint: String,
    pub auth_type: AuthType,
    pub credential: Option<Vec<u8>>,
}

#[async_trait]
pub trait McpStore: Send + Sync {
    async fn tools(
        &self,
        actor: AuthSession,
        query: PageQuery,
    ) -> Result<Page<McpToolDTO>, McpError>;
    async fn logs(
        &self,
        actor: AuthSession,
        query: PageQuery,
    ) -> Result<Page<InvocationLog>, McpError>;
    async fn register(&self, actor: AuthSession, tool: NewTool) -> Result<McpToolDTO, McpError>;
    async fn update(
        &self,
        actor: AuthSession,
        tool: Uuid,
        active: Option<bool>,
        rate: Option<i32>,
        credential: Option<Vec<u8>>,
    ) -> Result<McpToolDTO, McpError>;
    async fn reserve(&self, actor: AuthSession, tool: Uuid) -> Result<Invocation, McpError>;
    async fn finish(
        &self,
        actor: AuthSession,
        tool: Uuid,
        log: Uuid,
        status: i32,
        duration: i32,
    ) -> Result<(), McpError>;
}

pub trait ConnectorSecrets: Send + Sync {
    fn seal(&self, company: Uuid, tool: Uuid, key: &[u8]) -> Result<Vec<u8>, McpError>;
    fn open(
        &self,
        company: Uuid,
        tool: Uuid,
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, McpError>;
}

#[async_trait]
pub trait McpTransport: Send + Sync {
    fn approved_endpoint(&self, company: Uuid, endpoint: &str) -> Option<String>;
    async fn health(
        &self,
        company: Uuid,
        endpoint: &str,
        auth: AuthType,
        key: Option<&[u8]>,
    ) -> Result<HealthStatus, McpError>;
}

pub struct McpService {
    pub store: Arc<dyn McpStore>,
    pub secrets: Arc<dyn ConnectorSecrets>,
    pub transport: Arc<dyn McpTransport>,
}

fn limit(rate: i32) -> Result<(), McpError> {
    (1..=60)
        .contains(&rate)
        .then_some(())
        .ok_or(McpError::Invalid)
}

fn validate_page(query: PageQuery) -> Result<PageQuery, McpError> {
    if !(1..=100).contains(&query.page_size) || query.page == 0 || query.page > 10_000 {
        return Err(McpError::Invalid);
    }
    Ok(query)
}

impl McpService {
    pub async fn tools(
        &self,
        actor: AuthSession,
        query: PageQuery,
    ) -> Result<Page<McpToolDTO>, McpError> {
        self.store.tools(actor, validate_page(query)?).await
    }

    pub async fn logs(
        &self,
        actor: AuthSession,
        query: PageQuery,
    ) -> Result<Page<InvocationLog>, McpError> {
        self.store.logs(actor, validate_page(query)?).await
    }

    pub async fn register(
        &self,
        actor: AuthSession,
        input: RegisterToolRequest,
    ) -> Result<McpToolDTO, McpError> {
        let key = input.api_key.map(Zeroizing::new);
        limit(input.rate_limit_per_min)?;
        if input.tool_name != HEALTH_TOOL
            || matches!(input.auth_type, AuthType::None) == key.is_some()
        {
            return Err(McpError::Invalid);
        }
        let endpoint = self
            .transport
            .approved_endpoint(actor.company_id, &input.endpoint_url)
            .ok_or(McpError::Denied)?;
        let id = Uuid::new_v4();
        let credential = self.seal_key(actor.company_id, id, key)?;
        self.store
            .register(
                actor,
                NewTool {
                    id,
                    endpoint,
                    auth_type: input.auth_type,
                    credential,
                    rate_limit: input.rate_limit_per_min,
                },
            )
            .await
    }

    pub async fn update(
        &self,
        actor: AuthSession,
        tool: Uuid,
        input: UpdateToolRequest,
    ) -> Result<McpToolDTO, McpError> {
        let key = input.api_key.map(Zeroizing::new);
        if let Some(rate) = input.rate_limit_per_min {
            limit(rate)?;
        }
        if key.is_none() && input.is_active.is_none() && input.rate_limit_per_min.is_none() {
            return Err(McpError::Invalid);
        }
        let credential = self.seal_key(actor.company_id, tool, key)?;
        self.store
            .update(
                actor,
                tool,
                input.is_active,
                input.rate_limit_per_min,
                credential,
            )
            .await
    }

    fn seal_key(
        &self,
        company: Uuid,
        tool: Uuid,
        key: Option<Zeroizing<String>>,
    ) -> Result<Option<Vec<u8>>, McpError> {
        key.map(|key| {
            if !(1..=1024).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(McpError::Invalid);
            }
            self.secrets.seal(company, tool, key.as_bytes())
        })
        .transpose()
    }

    pub async fn invoke(
        &self,
        actor: AuthSession,
        tool: Uuid,
    ) -> Result<InvokeToolResponse, McpError> {
        let reservation = self.store.reserve(actor, tool).await?;
        let start = Instant::now();
        let result =
            match tokio::time::timeout(DEADLINE, self.health(actor.company_id, tool, &reservation))
                .await
            {
                Ok(result) => result,
                Err(_) => Err(McpError::Timeout),
            };
        let duration_ms = i32::try_from(start.elapsed().as_millis()).unwrap_or(i32::MAX);
        let response_status = result.as_ref().map_or_else(|error| error.status(), |_| 200);
        self.store
            .finish(
                actor,
                tool,
                reservation.log_id,
                i32::from(response_status),
                duration_ms,
            )
            .await?;
        Ok(InvokeToolResponse {
            log_id: reservation.log_id,
            tool_id: tool,
            status: result?,
            duration_ms,
        })
    }

    async fn health(
        &self,
        company: Uuid,
        tool: Uuid,
        reservation: &Invocation,
    ) -> Result<HealthStatus, McpError> {
        let key = reservation
            .credential
            .as_ref()
            .map(|sealed| self.secrets.open(company, tool, sealed))
            .transpose()?;
        self.transport
            .health(
                company,
                &reservation.endpoint,
                reservation.auth_type,
                key.as_ref().map(|key| key.as_slice()),
            )
            .await
    }
}
