use std::{collections::HashSet, sync::Arc};

use async_trait::async_trait;
use serde_json::{json, Map, Value};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::domain::{entities::rbac::*, AuthSession};

pub struct NewUser {
    pub username: String,
    pub full_name: String,
    pub email: Option<String>,
    pub password_hash: Option<String>,
    pub is_hris_user: bool,
    pub primary_company_id: Option<Uuid>,
    pub primary_area_id: Option<Uuid>,
    pub status: UserStatus,
    pub roles: Vec<Uuid>,
}

#[async_trait]
pub trait RecoveryHasher: Send + Sync {
    async fn hash_recovery(&self, password: Zeroizing<String>) -> Result<String, RbacError>;
}

#[async_trait]
pub trait RbacStore: Send + Sync {
    async fn is_platform_admin(&self, actor: AuthSession) -> Result<bool, RbacError>;
    async fn has_permission(
        &self,
        user_id: Uuid,
        company_id: Uuid,
        section: Section,
        action: Action,
    ) -> Result<bool, RbacError>;
    async fn list_users(&self, company: Uuid, query: UserListQuery) -> Result<UserPage, RbacError>;
    async fn user_form_options(&self, actor: AuthSession) -> Result<UserFormOptions, RbacError>;
    async fn area_access(
        &self,
        actor: AuthSession,
        target: Uuid,
    ) -> Result<Vec<DelegableArea>, RbacError>;
    async fn change_area_access(
        &self,
        actor: AuthSession,
        target: Uuid,
        change: AreaAccessChange,
    ) -> Result<(), RbacError>;
    async fn create_user(&self, actor: AuthSession, user: NewUser) -> Result<UserDTO, RbacError>;
    async fn update_user(
        &self,
        actor: AuthSession,
        target: Uuid,
        profile: Value,
        roles: Option<Vec<Uuid>>,
    ) -> Result<UserDTO, RbacError>;
    async fn remove_user(&self, actor: AuthSession, target: Uuid) -> Result<(), RbacError>;
    async fn list_roles(&self, company: Uuid) -> Result<Vec<RoleDTO>, RbacError>;
    async fn role_options(&self, actor: AuthSession) -> Result<RoleOptions, RbacError>;
    async fn create_role(
        &self,
        actor: AuthSession,
        role: RoleMetadataRequest,
    ) -> Result<RoleDTO, RbacError>;
    async fn update_role(
        &self,
        actor: AuthSession,
        target: Uuid,
        role: RoleMetadataRequest,
    ) -> Result<RoleDTO, RbacError>;
    async fn remove_role(&self, actor: AuthSession, target: Uuid) -> Result<(), RbacError>;
    async fn permissions(
        &self,
        company: Uuid,
        role: Uuid,
    ) -> Result<Vec<PermissionMatrixDTO>, RbacError>;
    async fn replace_permissions(
        &self,
        actor: AuthSession,
        role: Uuid,
        matrix: Vec<PermissionMatrixDTO>,
    ) -> Result<Vec<PermissionMatrixDTO>, RbacError>;
}

pub struct RbacService {
    pub store: Arc<dyn RbacStore>,
    pub passwords: Arc<dyn RecoveryHasher>,
}

fn bounded(value: String, max: usize) -> Result<String, RbacError> {
    let value = value.trim();
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err(RbacError::Invalid);
    }
    Ok(value.to_owned())
}

fn normalize_role(mut input: RoleMetadataRequest) -> Result<RoleMetadataRequest, RbacError> {
    input.role_code = bounded(input.role_code, 64)?.to_ascii_uppercase();
    if !input
        .role_code
        .bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(RbacError::Invalid);
    }
    input.role_name = bounded(input.role_name, 160)?;
    input.description = input
        .description
        .map(|text| bounded(text, 1024))
        .transpose()?;
    Ok(input)
}

fn email(value: Option<String>) -> Result<Option<String>, RbacError> {
    value
        .map(|value| {
            let value = bounded(value, 254)?;
            let Some((local, domain)) = value.split_once('@') else {
                return Err(RbacError::Invalid);
            };
            if local.is_empty()
                || domain.is_empty()
                || domain.contains('@')
                || value.chars().any(char::is_whitespace)
            {
                return Err(RbacError::Invalid);
            }
            Ok(value)
        })
        .transpose()
}

fn roles(company: Uuid, items: Vec<RoleAssignment>) -> Result<Vec<Uuid>, RbacError> {
    if items.len() > 64 {
        return Err(RbacError::Invalid);
    }
    let mut seen = HashSet::new();
    items
        .into_iter()
        .map(|item| {
            if item.company_id != company {
                return Err(RbacError::Forbidden);
            }
            if !seen.insert(item.role_id) {
                return Err(RbacError::Invalid);
            }
            Ok(item.role_id)
        })
        .collect()
}

fn placement(company: Uuid, primary: Option<Uuid>, area: Option<Uuid>) -> Result<(), RbacError> {
    if primary.is_some_and(|id| id != company) {
        return Err(RbacError::Forbidden);
    }
    if primary.is_some() != area.is_some() {
        return Err(RbacError::Invalid);
    }
    Ok(())
}

impl RbacService {
    async fn password(&self, password: Option<String>) -> Result<Option<String>, RbacError> {
        let Some(password) = password.map(Zeroizing::new) else {
            return Ok(None);
        };
        if !(12..=1024).contains(&password.len()) {
            return Err(RbacError::Invalid);
        }
        self.passwords.hash_recovery(password).await.map(Some)
    }

    pub async fn list_users(
        &self,
        company: Uuid,
        query: UserListQuery,
    ) -> Result<UserPage, RbacError> {
        if query.page == 0
            || !(1..=100).contains(&query.page_size)
            || query
                .q
                .as_ref()
                .is_some_and(|search| search.len() > 256 || search.chars().any(char::is_control))
        {
            return Err(RbacError::Invalid);
        }
        self.store.list_users(company, query).await
    }

    pub async fn change_area_access(
        &self,
        actor: AuthSession,
        target: Uuid,
        change: AreaAccessChange,
    ) -> Result<(), RbacError> {
        let count = change.add.len() + change.remove.len();
        let unique = change
            .add
            .iter()
            .chain(&change.remove)
            .collect::<HashSet<_>>();
        if !(1..=256).contains(&count) || unique.len() != count {
            return Err(RbacError::Invalid);
        }
        self.store.change_area_access(actor, target, change).await
    }

    pub async fn create_user(
        &self,
        actor: AuthSession,
        input: CreateUserRequest,
    ) -> Result<UserDTO, RbacError> {
        placement(
            actor.company_id,
            input.primary_company_id,
            input.primary_area_id,
        )?;
        let roles = roles(actor.company_id, input.role_assignments)?;
        if roles.is_empty() || (input.is_hris_user && input.primary_company_id.is_none()) {
            return Err(RbacError::Invalid);
        }
        let user = NewUser {
            username: bounded(input.username, 256)?,
            full_name: bounded(input.full_name, 200)?,
            email: email(input.email)?,
            password_hash: self.password(input.password).await?,
            is_hris_user: input.is_hris_user,
            primary_company_id: input.primary_company_id,
            primary_area_id: input.primary_area_id,
            status: input.status,
            roles,
        };
        self.store.create_user(actor, user).await
    }

    pub async fn update_user(
        &self,
        actor: AuthSession,
        target: Uuid,
        input: UpdateUserRequest,
    ) -> Result<UserDTO, RbacError> {
        let mut profile = Map::new();
        if let Some(username) = input.username {
            profile.insert("username".into(), json!(bounded(username, 256)?));
        }
        if let Some(name) = input.full_name {
            profile.insert("full_name".into(), json!(bounded(name, 200)?));
        }
        if let Some(value) = input.email {
            profile.insert("email".into(), json!(email(value)?));
        }
        if let Some(value) = input.status {
            profile.insert("status".into(), json!(value));
        }
        if let Some(value) = input.is_hris_user {
            profile.insert("is_hris_user".into(), json!(value));
        }
        match (input.primary_company_id, input.primary_area_id) {
            (Some(company), Some(area)) => {
                placement(actor.company_id, company, area)?;
                profile.insert("primary_company_id".into(), json!(company));
                profile.insert("primary_area_id".into(), json!(area));
            }
            (None, None) => {}
            _ => return Err(RbacError::Invalid),
        }
        let roles = input
            .role_assignments
            .map(|items| roles(actor.company_id, items))
            .transpose()?;
        if let Some(password_hash) = self.password(input.password).await? {
            profile.insert("local_password_hash".into(), json!(password_hash));
        }
        if roles.is_none() && profile.is_empty() {
            return Err(RbacError::Invalid);
        }
        self.store
            .update_user(actor, target, Value::Object(profile), roles)
            .await
    }

    pub async fn create_role(
        &self,
        actor: AuthSession,
        input: RoleMetadataRequest,
    ) -> Result<RoleDTO, RbacError> {
        self.store.create_role(actor, normalize_role(input)?).await
    }

    pub async fn update_role(
        &self,
        actor: AuthSession,
        target: Uuid,
        input: RoleMetadataRequest,
    ) -> Result<RoleDTO, RbacError> {
        self.store
            .update_role(actor, target, normalize_role(input)?)
            .await
    }

    pub async fn replace_permissions(
        &self,
        actor: AuthSession,
        role: Uuid,
        matrix: Vec<PermissionMatrixDTO>,
    ) -> Result<Vec<PermissionMatrixDTO>, RbacError> {
        let mut seen = HashSet::new();
        if matrix.len() > 64 || !matrix.iter().all(|entry| seen.insert(entry.sub_module_id)) {
            return Err(RbacError::Invalid);
        }
        self.store.replace_permissions(actor, role, matrix).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rbac_company_assignments_are_scoped_and_unique() {
        let company = Uuid::new_v4();
        let role = Uuid::new_v4();
        assert!(matches!(
            roles(
                company,
                vec![RoleAssignment {
                    company_id: Uuid::new_v4(),
                    role_id: role
                }]
            ),
            Err(RbacError::Forbidden)
        ));
        assert!(matches!(
            roles(
                company,
                (0..2)
                    .map(|_| RoleAssignment {
                        company_id: company,
                        role_id: role
                    })
                    .collect()
            ),
            Err(RbacError::Invalid)
        ));
        assert_eq!(
            roles(
                company,
                vec![RoleAssignment {
                    company_id: company,
                    role_id: role
                }]
            )
            .unwrap(),
            vec![role]
        );
    }
}
