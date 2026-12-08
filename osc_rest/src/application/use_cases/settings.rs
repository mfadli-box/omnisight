use std::sync::Arc;

use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::{
    entities::{rbac::RbacError, settings::*},
    traits::hris_repository::HrisClient,
    AuthSession,
};

#[async_trait]
pub trait SettingsStore: Send + Sync {
    async fn companies(
        &self,
        actor: AuthSession,
        query: CompanyListQuery,
    ) -> Result<Vec<CompanyDTO>, RbacError>;
    async fn options(&self, actor: AuthSession) -> Result<SettingsOptions, RbacError>;
    async fn create_company(
        &self,
        actor: AuthSession,
        input: CreateCompanyRequest,
    ) -> Result<CompanyDTO, RbacError>;
    async fn update_company(
        &self,
        actor: AuthSession,
        target: Uuid,
        input: UpdateCompanyRequest,
    ) -> Result<CompanyDTO, RbacError>;
    async fn areas(&self, actor: AuthSession, query: AreaListQuery) -> Result<AreaPage, RbacError>;
    async fn create_area(
        &self,
        actor: AuthSession,
        input: CreateAreaRequest,
    ) -> Result<AreaDTO, RbacError>;
    async fn update_area(
        &self,
        actor: AuthSession,
        target: Uuid,
        input: UpdateAreaRequest,
    ) -> Result<AreaDTO, RbacError>;
}

pub struct SettingsService {
    pub store: Arc<dyn SettingsStore>,
    pub hris: Arc<dyn HrisClient>,
}

fn clean_text(value: &mut String, limit: usize) -> Result<(), RbacError> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > limit || trimmed.chars().any(char::is_control) {
        return Err(RbacError::Invalid);
    }
    *value = trimmed.to_owned();
    Ok(())
}

fn clean_code(value: &mut String) -> Result<(), RbacError> {
    clean_text(value, 32)?;
    value.make_ascii_uppercase();
    if !value.as_bytes()[0].is_ascii_alphanumeric()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(RbacError::Invalid);
    }
    Ok(())
}

fn clean_fields(code: Option<&mut String>, name: Option<&mut String>) -> Result<(), RbacError> {
    if let Some(code) = code {
        clean_code(code)?;
    }
    if let Some(name) = name {
        clean_text(name, 160)?;
    }
    Ok(())
}

impl SettingsService {
    fn clean_hris(&self, url: Option<&mut String>) -> Result<(), RbacError> {
        if let Some(url) = url {
            clean_text(url, 2048)?;
            if !self.hris.endpoint_allowed(url) {
                return Err(RbacError::Invalid);
            }
        }
        Ok(())
    }

    pub async fn create_company(
        &self,
        actor: AuthSession,
        mut input: CreateCompanyRequest,
    ) -> Result<CompanyDTO, RbacError> {
        clean_fields(Some(&mut input.company_code), Some(&mut input.company_name))?;
        self.clean_hris(input.hris_link.as_mut())?;
        self.store.create_company(actor, input).await
    }

    pub async fn update_company(
        &self,
        actor: AuthSession,
        target: Uuid,
        mut input: UpdateCompanyRequest,
    ) -> Result<CompanyDTO, RbacError> {
        if input.company_code.is_none()
            && input.company_name.is_none()
            && input.hris_link.is_none()
            && input.is_active.is_none()
        {
            return Err(RbacError::Invalid);
        }
        clean_fields(input.company_code.as_mut(), input.company_name.as_mut())?;
        self.clean_hris(input.hris_link.as_mut().and_then(Option::as_mut))?;
        self.store.update_company(actor, target, input).await
    }

    pub async fn areas(
        &self,
        actor: AuthSession,
        mut query: AreaListQuery,
    ) -> Result<AreaPage, RbacError> {
        if query.page == 0 || !(1..=100).contains(&query.page_size) {
            return Err(RbacError::Invalid);
        }
        for value in [&mut query.q, &mut query.code, &mut query.name] {
            if value.as_ref().is_some_and(|text| text.trim().is_empty()) {
                *value = None;
            }
            if let Some(text) = value {
                clean_text(text, 256)?;
            }
        }
        self.store.areas(actor, query).await
    }

    pub async fn create_area(
        &self,
        actor: AuthSession,
        mut input: CreateAreaRequest,
    ) -> Result<AreaDTO, RbacError> {
        clean_fields(Some(&mut input.area_code), Some(&mut input.area_name))?;
        self.store.create_area(actor, input).await
    }

    pub async fn update_area(
        &self,
        actor: AuthSession,
        target: Uuid,
        mut input: UpdateAreaRequest,
    ) -> Result<AreaDTO, RbacError> {
        if input.area_code.is_none() && input.area_name.is_none() && input.is_active.is_none() {
            return Err(RbacError::Invalid);
        }
        clean_fields(input.area_code.as_mut(), input.area_name.as_mut())?;
        self.store.update_area(actor, target, input).await
    }
}
