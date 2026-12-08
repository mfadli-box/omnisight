use std::sync::Arc;

use async_trait::async_trait;

use crate::domain::{
    entities::{cmdb::*, rbac::RbacError},
    AuthSession,
};

#[async_trait]
pub trait CmdbStore: Send + Sync {
    async fn list_stores(
        &self,
        actor: AuthSession,
        query: StoreListQuery,
    ) -> Result<StorePage, RbacError>;
    async fn store_options(&self, actor: AuthSession) -> Result<StoreOptions, RbacError>;
    async fn store_details(
        &self,
        actor: AuthSession,
        code: &str,
    ) -> Result<StoreDetailsResponse, RbacError>;
    async fn create_store(
        &self,
        actor: AuthSession,
        input: CreateStoreRequest,
    ) -> Result<StoreDTO, RbacError>;
    async fn update_store(
        &self,
        actor: AuthSession,
        code: &str,
        input: UpdateStoreRequest,
    ) -> Result<Option<StoreDTO>, RbacError>;
    async fn list_servers(&self, actor: AuthSession) -> Result<Vec<ServerDTO>, RbacError>;
    async fn list_subnets(&self, actor: AuthSession) -> Result<Vec<SubnetDTO>, RbacError>;
}

pub struct CmdbService(pub Arc<dyn CmdbStore>);

fn text(value: &str, limit: usize) -> Result<(), RbacError> {
    if value.is_empty() || value.len() > limit || value.chars().any(char::is_control) {
        return Err(RbacError::Invalid);
    }
    Ok(())
}

fn clean(value: &mut String, limit: usize) -> Result<(), RbacError> {
    let trimmed = value.trim();
    text(trimmed, limit)?;
    *value = trimmed.to_owned();
    Ok(())
}

fn phone_fields(
    phone_type: Option<&mut String>,
    phone_number: Option<&mut String>,
    imei: Option<&str>,
) -> Result<(), RbacError> {
    for value in [phone_type, phone_number].into_iter().flatten() {
        clean(value, 128)?;
    }
    if imei
        .is_some_and(|value| value.len() != 15 || !value.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(RbacError::Invalid);
    }
    Ok(())
}

fn store_code(code: &str) -> Result<(), RbacError> {
    let mut bytes = code.bytes();
    let alphanumeric = |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit();
    if code.len() > 32
        || !bytes.next().is_some_and(alphanumeric)
        || !bytes.all(|byte| alphanumeric(byte) || matches!(byte, b'_' | b'-'))
    {
        return Err(RbacError::Invalid);
    }
    Ok(())
}

impl CmdbService {
    pub async fn list_stores(
        &self,
        actor: AuthSession,
        mut query: StoreListQuery,
    ) -> Result<StorePage, RbacError> {
        if query.page == 0 || !(1..=100).contains(&query.page_size) {
            return Err(RbacError::Invalid);
        }
        if let Some(area_code) = &mut query.area_code {
            clean(area_code, 128)?;
        }
        query.q = query
            .q
            .map(|q| q.trim().to_owned())
            .filter(|q| !q.is_empty());
        if let Some(q) = &query.q {
            text(q, 256)?;
        }
        query.store_name = query
            .store_name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        if let Some(name) = &query.store_name {
            text(name, 160)?;
        }
        self.0.list_stores(actor, query).await
    }

    pub async fn store_details(
        &self,
        actor: AuthSession,
        code: &str,
    ) -> Result<StoreDetailsResponse, RbacError> {
        store_code(code)?;
        self.0.store_details(actor, code).await
    }

    pub async fn create_store(
        &self,
        actor: AuthSession,
        mut input: CreateStoreRequest,
    ) -> Result<StoreDTO, RbacError> {
        store_code(&input.store_code)?;
        clean(&mut input.store_name, 160)?;
        phone_fields(
            input.phone_type.as_mut(),
            input.phone_number.as_mut(),
            input.phone_imei.as_deref(),
        )?;
        self.0.create_store(actor, input).await
    }

    pub async fn update_store(
        &self,
        actor: AuthSession,
        code: &str,
        mut input: UpdateStoreRequest,
    ) -> Result<Option<StoreDTO>, RbacError> {
        store_code(code)?;
        if let Some(name) = &mut input.store_name {
            clean(name, 160)?;
        }
        phone_fields(
            input.phone_type.as_mut().and_then(Option::as_mut),
            input.phone_number.as_mut().and_then(Option::as_mut),
            input.phone_imei.as_ref().and_then(|imei| imei.as_deref()),
        )?;
        if input.area_id.is_none()
            && input.store_name.is_none()
            && input.ip_address.is_none()
            && input.phone_type.is_none()
            && input.phone_number.is_none()
            && input.phone_imei.is_none()
            && input.status.is_none()
        {
            return Err(RbacError::Invalid);
        }
        self.0.update_store(actor, code, input).await
    }
}
