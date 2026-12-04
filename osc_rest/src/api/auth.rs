use crate::{
    application::verify_identity,
    domain::auth::hris_client::{CredentialProof, LoginError},
    infrastructure::hris::HrisClient,
    middleware::rbac::{Action, Claims, RbacState},
};
use axum::{
    extract::{ConnectInfo, DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use data_encoding::BASE32_NOPAD;
use jsonwebtoken::{encode, EncodingKey, Header};
use ring::hmac;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{types::Uuid, PgPool};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Auth {
    db: PgPool,
    hris: HrisClient,
    signing_key: EncodingKey,
    verifier: RbacState,
    attempts: Mutex<HashMap<IpAddr, (Instant, u32)>>,
    challenges: Mutex<HashMap<Uuid, Challenge>>,
}
#[derive(Clone)]
struct Challenge {
    user: Uuid,
    company: Uuid,
    recovery: bool,
    expires: Instant,
    remaining: u8,
}

pub fn router(db: PgPool, secret: &str, hosts: &str) -> Result<Router, &'static str> {
    let bytes = STANDARD
        .decode(secret)
        .map_err(|_| "invalid JWT key encoding")?;
    if bytes.len() < 32 {
        return Err("JWT key requires at least 32 bytes");
    }
    let state = Arc::new(Auth {
        verifier: RbacState::new(db.clone(), secret, "CM01", Action::Read)?,
        db,
        hris: HrisClient::new(hosts).map_err(|_| "invalid HRIS configuration")?,
        signing_key: EncodingKey::from_secret(&bytes),
        attempts: Mutex::default(),
        challenges: Mutex::default(),
    });
    let routes = Router::new()
        .route("/login", post(login))
        .route("/mfa/verify", post(verify_mfa));
    let shell = Router::new()
        .route("/api/v1/auth/me", get(profile).patch(update_profile))
        .route("/api/v1/auth/logout", post(logout))
        .route("/api/v1/tenant/companies", get(companies))
        .route("/api/v1/tenant/areas", get(areas))
        .route("/api/v1/tenant/switch", post(switch_tenant));
    Ok(shell
        .route("/baas/v1/public/companies", get(list_companies))
        .nest("/api/v1/auth", routes.clone())
        .nest("/baas/v1/auth", routes)
        .layer(DefaultBodyLimit::max(8192))
        .with_state(state))
}

#[derive(Deserialize)]
struct Login {
    company_id: Uuid,
    username: String,
    password: String,
}
#[derive(Deserialize)]
struct Verify {
    mfa_challenge_token: Uuid,
    otp: String,
}

type Reply = Result<Json<Value>, StatusCode>;

async fn list_companies(State(auth): State<Arc<Auth>>) -> Reply {
    let query = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT company_id, company_name FROM dat_company WHERE is_active
         ORDER BY company_name, company_id",
    );
    let companies = tokio::time::timeout(Duration::from_secs(3), query.fetch_all(&auth.db))
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let data: Vec<_> = companies
        .into_iter()
        .map(|(company_id, company_name)| json!({"company_id": company_id, "company_name": company_name}))
        .collect();
    Ok(Json(json!({"data": data})))
}

async fn login(
    State(auth): State<Arc<Auth>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(input): Json<Login>,
) -> Reply {
    if input.username.is_empty() || input.username.len() > 200 || input.password.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    {
        let now = Instant::now();
        let mut attempts = auth.attempts.lock().unwrap();
        attempts.retain(|_, (end, _)| *end > now);
        if attempts.len() >= 8192 && !attempts.contains_key(&peer.ip()) {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        let (_, count) = attempts
            .entry(peer.ip())
            .or_insert((now + Duration::from_secs(60), 0));
        if *count >= 30 {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        *count += 1;
    }
    let (user, proof) = verify_identity(&auth.db, &auth.hris, &input.username, &input.password)
        .await
        .map_err(|e| match e {
            LoginError::Denied => StatusCode::UNAUTHORIZED,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        })?;
    let (role, mfa, _) = grant(&auth.db, user, input.company_id).await?;
    let recovery = matches!(proof, CredentialProof::Recovery);
    if !mfa {
        let scope = SessionScope {
            user,
            company: input.company_id,
            role,
            area: None,
            mfa: false,
        };
        let token = issue_session(&auth, scope, timestamp() as i64 + 3600, None).await?;
        return Ok(login_reply(token, recovery));
    }
    let now = Instant::now();
    let mut pending = auth.challenges.lock().unwrap();
    pending.retain(|_, c| c.expires > now);
    if pending.len() >= 8192 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    let token = Uuid::new_v4();
    pending.insert(
        token,
        Challenge {
            user,
            company: input.company_id,
            recovery,
            expires: now + Duration::from_secs(300),
            remaining: 5,
        },
    );
    Ok(Json(
        json!({"data":{"mfa_required":true, "mfa_challenge_token":token,"warning_flag":recovery}}),
    ))
}

async fn grant(
    db: &PgPool,
    user: Uuid,
    company: Uuid,
) -> Result<(Uuid, bool, Option<String>), StatusCode> {
    sqlx::query_as(
        "SELECT g.role_id, (u.is_mfa_enabled OR c.is_mfa_active OR home.is_mfa_active), u.mfa_secret FROM trx_user_company g
        JOIN dat_user u ON u.user_id=g.user_id AND u.is_active
        JOIN dat_company c ON c.company_id=g.company_id AND c.is_active
        JOIN dat_employee e ON e.user_id=u.user_id AND e.is_active
        JOIN dat_company home ON home.company_id=e.home_company_id AND home.is_active
        WHERE g.user_id=$1 AND g.company_id=$2",
    )
    .bind(user)
    .bind(company)
    .fetch_optional(db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .ok_or(StatusCode::UNAUTHORIZED)
}

async fn verify_mfa(State(auth): State<Arc<Auth>>, Json(input): Json<Verify>) -> Reply {
    let token = input.mfa_challenge_token;
    let challenge = {
        let mut pending = auth.challenges.lock().unwrap();
        let c = pending.get_mut(&token).ok_or(StatusCode::UNAUTHORIZED)?;
        if c.expires <= Instant::now() || c.remaining == 0 {
            pending.remove(&token);
            return Err(StatusCode::UNAUTHORIZED);
        }
        c.remaining -= 1;
        c.clone()
    };
    let (role, enabled, secret) = grant(&auth.db, challenge.user, challenge.company).await?;
    if !enabled || !secret.is_some_and(|s| valid_otp(&s, &input.otp, timestamp())) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let removed = auth.challenges.lock().unwrap().remove(&token);
    if !removed.is_some_and(|c| c.expires > Instant::now()) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let scope = SessionScope {
        user: challenge.user,
        company: challenge.company,
        role,
        area: None,
        mfa: true,
    };
    let token = issue_session(&auth, scope, timestamp() as i64 + 3600, None).await?;
    Ok(login_reply(token, challenge.recovery))
}

fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn valid_otp(secret: &str, otp: &str, now: u64) -> bool {
    if otp.len() != 6 || !otp.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(key) = BASE32_NOPAD.decode(secret.trim_end_matches('=').to_ascii_uppercase().as_bytes())
    else {
        return false;
    };
    if key.is_empty() {
        return false;
    }
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &key);
    let step = now / 30;
    (step.saturating_sub(1)..=step + 1).any(|counter| {
        let mac = hmac::sign(&key, &counter.to_be_bytes());
        let bytes = mac.as_ref();
        let offset = (bytes[19] & 15) as usize;
        let value = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) & 0x7fff_ffff;
        format!("{:06}", value % 1_000_000) == otp
    })
}

struct SessionScope {
    user: Uuid,
    company: Uuid,
    role: Uuid,
    area: Option<Uuid>,
    mfa: bool,
}

async fn issue_session(
    auth: &Auth,
    scope: SessionScope,
    expiry: i64,
    replace: Option<Uuid>,
) -> Result<String, StatusCode> {
    let SessionScope {
        user,
        company,
        role,
        area,
        mfa,
    } = scope;
    let sid = Uuid::new_v4();
    let permissions: Value = sqlx::query_scalar(
        "SELECT COALESCE(jsonb_object_agg(m.sub_module_code, jsonb_build_object(
            'can_create', p.can_create, 'can_read', p.can_read, 'can_update', p.can_update,
            'can_delete', p.can_delete, 'can_execute', p.can_execute)), '{}'::jsonb)
         FROM dat_permission p JOIN dat_menu m ON m.menu_id = p.menu_id AND m.is_active
         WHERE p.role_id = $1",
    )
    .bind(role)
    .fetch_one(&auth.db)
    .await
    .map_err(unavailable)?;
    let claims = json!({"user_id":user,"company_id":company,"role_id":role,"permissions":permissions,
        "iat":timestamp(),"exp":expiry,"sid":sid,"area_id":area,"mfa":mfa});
    let token = encode(&Header::default(), &claims, &auth.signing_key)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let hash = ring::digest::digest(&ring::digest::SHA256, token.as_bytes());
    let mut tx = auth.db.begin().await.map_err(unavailable)?;
    if let Some(previous) = replace {
        let count = sqlx::query(
            "UPDATE trx_auth_session SET is_active=false
            WHERE session_id=$1 AND user_id=$2 AND is_active AND expires_at > now()",
        )
        .bind(previous)
        .bind(user)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?
        .rows_affected();
        if count == 0 {
            return Err(StatusCode::UNAUTHORIZED);
        }
    }
    sqlx::query(
        "INSERT INTO trx_auth_session
        (session_id,user_id,company_id,jwt_token_hash,ip_address,expires_at)
        VALUES ($1,$2,$3,$4,'0.0.0.0',to_timestamp($5))",
    )
    .bind(sid)
    .bind(user)
    .bind(company)
    .bind(data_encoding::HEXLOWER.encode(hash.as_ref()))
    .bind(expiry as f64)
    .execute(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(token)
}

fn login_reply(token: String, recovery: bool) -> Json<Value> {
    Json(json!({"data":{"access_token":token,"mfa_required":false,"warning_flag":recovery}}))
}

fn unavailable(_: sqlx::Error) -> StatusCode {
    StatusCode::SERVICE_UNAVAILABLE
}

async fn current(auth: &Auth, headers: &HeaderMap) -> Result<Claims, StatusCode> {
    let claims = auth
        .verifier
        .claims(headers)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if !auth
        .verifier
        .session_active(&claims)
        .await
        .map_err(unavailable)?
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let (role, need_mfa, _) = grant(&auth.db, claims.user_id, claims.company_id).await?;
    if role != claims.role_id || (need_mfa && !claims.mfa) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(claims)
}

async fn profile(State(auth): State<Arc<Auth>>, headers: HeaderMap) -> Reply {
    let claims = current(&auth, &headers).await?;
    let (name, email, role, mfa) = sqlx::query_as::<_, (String, String, String, bool)>(
        "SELECT e.full_name,u.email,r.role_name,(u.is_mfa_enabled OR c.is_mfa_active OR home.is_mfa_active)
         FROM dat_employee e JOIN dat_user u USING (user_id)
         JOIN dat_company home ON home.company_id=e.home_company_id
         JOIN dat_company c ON c.company_id=$2 JOIN dat_role r ON r.role_id=$3 WHERE e.user_id=$1",
    ).bind(claims.user_id).bind(claims.company_id).bind(claims.role_id)
        .fetch_one(&auth.db).await.map_err(unavailable)?;
    let granted = sqlx::query_as::<_, (String, bool, bool, bool, bool)>(
        "SELECT m.sub_module_code,p.can_read,p.can_execute,p.can_create,p.can_update
         FROM dat_permission p JOIN dat_menu m USING (menu_id) WHERE p.role_id=$1 AND m.is_active",
    )
    .bind(claims.role_id)
    .fetch_all(&auth.db)
    .await
    .map_err(unavailable)?;
    let permissions: Vec<_> = granted.into_iter().filter_map(|(code, read, execute, create, update)| {
        let token = claims.permissions.get(&code)?;
        Some(json!({
            "sub_module_code":code,"can_read":read && token.can_read,
            "can_execute":execute && token.can_execute,"can_create":create && token.can_create,
            "can_update":update && token.can_update
        }))
    }).collect();
    let active_area = match claims.area_id {
        Some(area) if area_allowed(&auth.db, claims.user_id, claims.company_id, area).await? => {
            Some(area)
        }
        _ => None,
    };
    Ok(Json(
        json!({"data":{"full_name":name,"email":email,"role_name":role,"is_mfa_active":mfa,
        "active_company_id":claims.company_id,"active_area_id":active_area,"permissions":permissions}}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileEdit {
    full_name: String,
}

async fn update_profile(
    State(auth): State<Arc<Auth>>,
    headers: HeaderMap,
    Json(input): Json<ProfileEdit>,
) -> Result<StatusCode, StatusCode> {
    let claims = current(&auth, &headers).await?;
    let name = input.full_name.trim();
    if name.is_empty() || name.chars().count() > 150 || name.chars().any(char::is_control) {
        return Err(StatusCode::BAD_REQUEST);
    }
    sqlx::query("UPDATE dat_employee SET full_name=$1 WHERE user_id=$2 AND is_active")
        .bind(name)
        .bind(claims.user_id)
        .execute(&auth.db)
        .await
        .map_err(unavailable)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn companies(State(auth): State<Arc<Auth>>, headers: HeaderMap) -> Reply {
    let claims = current(&auth, &headers).await?;
    let rows = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT c.company_id,c.company_name
        FROM trx_user_company g JOIN dat_company c USING (company_id)
        WHERE g.user_id=$1 AND c.is_active ORDER BY c.company_name,c.company_id",
    )
    .bind(claims.user_id)
    .fetch_all(&auth.db)
    .await
    .map_err(unavailable)?;
    let data: Vec<_> = rows
        .into_iter()
        .map(|(id, name)| json!({"company_id":id,"company_name":name}))
        .collect();
    Ok(Json(json!({"data":data})))
}

async fn areas(State(auth): State<Arc<Auth>>, headers: HeaderMap) -> Reply {
    let claims = current(&auth, &headers).await?;
    let company = headers
        .get("x-company-id")
        .map(|value| {
            value
                .to_str()
                .ok()
                .and_then(|value| Uuid::parse_str(value).ok())
                .ok_or(StatusCode::BAD_REQUEST)
        })
        .transpose()?
        .unwrap_or(claims.company_id);
    grant(&auth.db, claims.user_id, company).await?;
    let mut tx = crate::infrastructure::area_scope::for_user(&auth.db, claims.user_id, company)
        .await
        .map_err(unavailable)?;
    let rows = sqlx::query_as::<_, (Uuid, String)>("SELECT a.area_id,a.area_name FROM trx_user_area g
       JOIN dat_area a USING (company_id,area_id) WHERE g.user_id=$1 AND g.company_id=$2 AND a.is_active
       ORDER BY a.area_name,a.area_id").bind(claims.user_id).bind(company)
       .fetch_all(&mut *tx).await.map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    let data: Vec<_> = rows
        .into_iter()
        .map(|(id, name)| json!({"area_id":id,"area_name":name}))
        .collect();
    Ok(Json(json!({"data":data})))
}

async fn area_allowed(
    db: &PgPool,
    user: Uuid,
    company: Uuid,
    area: Uuid,
) -> Result<bool, StatusCode> {
    let mut tx = crate::infrastructure::area_scope::for_user(db, user, company)
        .await
        .map_err(unavailable)?;
    let allowed = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM trx_user_area g JOIN dat_area a USING (company_id,area_id)
        WHERE g.user_id=$1 AND g.company_id=$2 AND g.area_id=$3 AND a.is_active)",
    )
    .bind(user)
    .bind(company)
    .bind(area)
    .fetch_one(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(allowed)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    company_id: Uuid,
    area_id: Option<Uuid>,
}

async fn switch_tenant(
    State(auth): State<Arc<Auth>>,
    headers: HeaderMap,
    Json(input): Json<Switch>,
) -> Reply {
    let claims = current(&auth, &headers).await?;
    let (role, need_mfa, _) = grant(&auth.db, claims.user_id, input.company_id).await?;
    if need_mfa && !claims.mfa {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(area) = input.area_id {
        if !area_allowed(&auth.db, claims.user_id, input.company_id, area).await? {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    let scope = SessionScope {
        user: claims.user_id,
        company: input.company_id,
        role,
        area: input.area_id,
        mfa: claims.mfa,
    };
    let token = issue_session(&auth, scope, claims.exp, claims.sid).await?;
    Ok(Json(json!({"data":{"access_token":token}})))
}

async fn logout(
    State(auth): State<Arc<Auth>>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    let claims = auth
        .verifier
        .claims(&headers)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let sid = claims.sid.ok_or(StatusCode::CONFLICT)?;
    sqlx::query("UPDATE trx_auth_session SET is_active=false WHERE session_id=$1 AND user_id=$2")
        .bind(sid)
        .bind(claims.user_id)
        .execute(&auth.db)
        .await
        .map_err(unavailable)?;
    Ok(StatusCode::NO_CONTENT)
}
