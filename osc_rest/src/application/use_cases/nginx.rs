use async_trait::async_trait;
use uuid::Uuid;

use super::audit::{is_capturing, record_change};

use crate::domain::{
    entities::{nginx::*, rbac::Action},
    AuthSession,
};

#[async_trait]
pub trait HostTransaction: Send {
    async fn get(&mut self, host: Uuid) -> Result<ProxyHostDTO, NginxError>;
    async fn save(&mut self, host: &ProxyHostDTO, create: bool) -> Result<(), NginxError>;
    async fn remove(&mut self, host: Uuid) -> Result<(), NginxError>;
    async fn commit(self: Box<Self>) -> Result<(), NginxError>;
}

#[async_trait]
pub trait NginxStore: Send + Sync {
    async fn list(&self, actor: AuthSession, query: HostQuery) -> Result<HostPage, NginxError>;
    async fn begin(
        &self,
        actor: AuthSession,
        action: Action,
    ) -> Result<Box<dyn HostTransaction>, NginxError>;
}

#[async_trait]
pub trait NginxOperation: Send {
    // Apply only this host and retain its prior file until the database commit.
    async fn apply(&mut self, host: &ProxyHostDTO, remove: bool) -> Result<(), NginxError>;
    async fn rollback(&mut self) -> Result<(), NginxError>;
    async fn check(&self, reload: bool) -> Result<NginxStatusDTO, NginxError>;
    async fn obtain_cert(&self, host: &ProxyHostDTO) -> Result<(String, String), NginxError>;
}

pub trait NginxController: Send + Sync {
    fn operation(&self) -> Result<Box<dyn NginxOperation>, NginxError>;
    fn approve(&self, host: &mut ProxyHostDTO) -> Result<(), NginxError>;
}

pub struct NginxService {
    pub store: Box<dyn NginxStore>,
    pub controller: Option<Box<dyn NginxController>>,
}

impl NginxService {
    pub async fn list(&self, actor: AuthSession, query: HostQuery) -> Result<HostPage, NginxError> {
        if query.page == 0 || query.page > 10_000 || !(1..=100).contains(&query.page_size) {
            return Err(NginxError::Invalid);
        }
        self.store.list(actor, query).await
    }

    fn controller(&self) -> Result<&dyn NginxController, NginxError> {
        self.controller.as_deref().ok_or(NginxError::Unavailable)
    }

    pub async fn create(
        &self,
        actor: AuthSession,
        input: CreateProxyHostRequest,
    ) -> Result<ProxyHostDTO, NginxError> {
        let mut host = ProxyHostDTO {
            host_id: Uuid::new_v4(),
            company_id: actor.company_id,
            domain_name: input.domain_name,
            upstream_url: input.upstream_url,
            upstreams: input.upstreams,
            ssl_enabled: false,
            ssl_cert_path: None,
            ssl_key_path: None,
            is_active: input.is_active,
        };
        let controller = self.controller()?;
        controller.approve(&mut host)?;
        let mut operation = controller.operation()?;
        let mut changes = self.store.begin(actor, Action::Create).await?;
        changes.save(&host, true).await?;
        Self::publish(changes, &mut *operation, &host, false).await?;
        if is_capturing() {
            record_change(host.host_id, None, Some(audit_host(&host)));
        }
        Ok(host)
    }

    pub async fn update(
        &self,
        actor: AuthSession,
        id: Uuid,
        input: UpdateProxyHostRequest,
    ) -> Result<ProxyHostDTO, NginxError> {
        let controller = self.controller()?;
        let mut operation = controller.operation()?;
        let mut changes = self.store.begin(actor, Action::Update).await?;
        let mut host = changes.get(id).await?;
        let before = is_capturing().then(|| audit_host(&host));
        let upstream_changed = input.upstream_url.is_some() || input.upstreams.is_some();
        if let Some(url) = input.upstream_url {
            host.upstream_url = url;
        }
        if let Some(pool) = input.upstreams {
            host.upstreams = pool;
        }
        if let Some(active) = input.is_active {
            host.is_active = active;
        }
        if let Some(ssl) = input.ssl_enabled {
            host.ssl_enabled = ssl;
        }
        if host.ssl_enabled && host.ssl_cert_path.is_none() {
            return Err(NginxError::Conflict);
        }
        // Deactivation remains possible when an upstream approval is withdrawn.
        if host.is_active || upstream_changed {
            controller.approve(&mut host)?;
        }
        changes.save(&host, false).await?;
        Self::publish(changes, &mut *operation, &host, false).await?;
        if before.is_some() {
            record_change(id, before, Some(audit_host(&host)));
        }
        Ok(host)
    }

    pub async fn delete(&self, actor: AuthSession, id: Uuid) -> Result<(), NginxError> {
        let mut operation = self.controller()?.operation()?;
        let mut changes = self.store.begin(actor, Action::Delete).await?;
        let host = changes.get(id).await?;
        changes.remove(id).await?;
        Self::publish(changes, &mut *operation, &host, true).await?;
        if is_capturing() {
            record_change(id, Some(audit_host(&host)), None);
        }
        Ok(())
    }

    pub async fn ssl(&self, actor: AuthSession, id: Uuid) -> Result<SslCertDTO, NginxError> {
        let controller = self.controller()?;
        let mut operation = controller.operation()?;
        let mut changes = self.store.begin(actor, Action::Update).await?;
        let mut host = changes.get(id).await?;
        if !host.is_active {
            return Err(NginxError::Conflict);
        }
        controller.approve(&mut host)?;
        changes.commit().await?;
        let (cert, key) = operation.obtain_cert(&host).await?;
        let mut changes = self.store.begin(actor, Action::Update).await?;
        let before = if is_capturing() {
            Some(audit_host(&changes.get(id).await?))
        } else {
            None
        };
        host.ssl_enabled = true;
        host.ssl_cert_path = Some(cert.clone());
        host.ssl_key_path = Some(key);
        changes.save(&host, false).await?;
        Self::publish(changes, &mut *operation, &host, false).await?;
        if before.is_some() {
            record_change(id, before, Some(audit_host(&host)));
        }
        Ok(SslCertDTO {
            host_id: id,
            domain_name: host.domain_name,
            ssl_cert_path: cert,
            ssl_enabled: true,
        })
    }

    pub async fn check(&self, reload: bool) -> Result<NginxStatusDTO, NginxError> {
        self.controller()?.operation()?.check(reload).await
    }

    async fn publish(
        changes: Box<dyn HostTransaction>,
        operation: &mut dyn NginxOperation,
        host: &ProxyHostDTO,
        remove: bool,
    ) -> Result<(), NginxError> {
        operation.apply(host, remove).await?;
        if let Err(error) = changes.commit().await {
            operation.rollback().await?;
            return Err(error);
        }
        Ok(())
    }
}

fn audit_host(host: &ProxyHostDTO) -> serde_json::Value {
    serde_json::json!({
        "domain_name": host.domain_name,
        "upstream_count": host.upstreams.len(),
        "ssl_enabled": host.ssl_enabled,
        "is_active": host.is_active,
    })
}
