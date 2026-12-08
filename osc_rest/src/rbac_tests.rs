use std::{
    env,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use osc_rest::{
    application::{rbac::RbacService, AuthService, Claims, Security, TokenKind},
    infrastructure::{
        hris_client::HrisClientImpl, postgres::PgAuthRepository,
        repositories::rbac_repo::RbacRepository, security::Crypto,
    },
    presentation::router::rbac_router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const COMPANY: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const OTHER: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);

pub(super) async fn token(admin: &PgPool, crypto: &Crypto, company: Uuid, user: Uuid) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let sid = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO public.trx_auth_session (id, company_id, user_id, refresh_id, expires_at)
                VALUES ($1,$2,$3,$4,now() + interval '5 minutes')",
    )
    .bind(sid)
    .bind(company)
    .bind(user)
    .bind(Uuid::new_v4())
    .execute(admin)
    .await
    .unwrap();
    crypto
        .sign(Claims {
            sub: user,
            company_id: company,
            sid,
            jti: Uuid::new_v4(),
            kind: TokenKind::Access,
            exp: now + 240,
            iss: "omnisight".into(),
            aud: "omnisight-rest".into(),
            recovery: false,
            // Kata peran di token bukan bukti adanya izin.
            roles: vec!["SUPER_ADMIN".into()],
        })
        .unwrap()
}

pub(super) async fn request(
    app: &Router,
    method: Method,
    path: &str,
    token: &str,
    company: Uuid,
    body: Value,
    expected: StatusCode,
) -> Value {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("x-company-id", company.to_string())
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    assert_eq!(status, expected, "{path}: {value}");
    value
}

fn flags(sub_module_id: Uuid, update: bool, delete: bool) -> Value {
    json!({"sub_module_id":sub_module_id, "can_view":true, "can_create":false,
           "can_update":update, "can_delete":delete, "can_export":false})
}

fn app_for(pool: PgPool, crypto: Arc<Crypto>) -> Router {
    let auth_repo = Arc::new(PgAuthRepository(pool.clone()));
    rbac_router(
        Arc::new(AuthService {
            users: auth_repo.clone(),
            hris: Arc::new(HrisClientImpl::new(vec![])),
            audit: auth_repo.clone(),
            sessions: auth_repo,
            security: crypto.clone(),
        }),
        Arc::new(RbacService {
            store: Arc::new(RbacRepository(pool)),
            passwords: crypto,
        }),
    )
}

#[tokio::test]
async fn rbac_routes_reject_invalid_company_and_token_before_database_access() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://127.0.0.1/unused")
        .unwrap();
    let app = app_for(pool, Arc::new(Crypto::new(&[9; 32], &[8; 32]).unwrap()));
    for (method, path) in [
        (Method::GET, "/api/v1/users".to_owned()),
        (Method::POST, "/api/v1/users".to_owned()),
        (Method::PUT, format!("/api/v1/users/{ADMIN}")),
        (Method::DELETE, format!("/api/v1/users/{ADMIN}")),
        (Method::GET, "/api/v1/roles".to_owned()),
        (Method::POST, "/api/v1/roles".to_owned()),
        (Method::GET, format!("/api/v1/roles/{ADMIN}/permissions")),
        (Method::PUT, format!("/api/v1/roles/{ADMIN}/permissions")),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method.clone())
                    .uri(&path)
                    .header("x-company-id", "not-a-company")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        request(
            &app,
            method,
            &path,
            "invalid",
            COMPANY,
            Value::Null,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL RBAC fixture; see the operation log"]
async fn rbac_postgres_permissions_are_live_and_company_scoped() {
    let admin =
        PgPool::connect(&env::var("RBAC_TEST_ADMIN_URL").expect("isolated fixture admin URL"))
            .await
            .unwrap();
    let pool =
        PgPool::connect(&env::var("RBAC_TEST_DATABASE_URL").expect("isolated fixture runtime URL"))
            .await
            .unwrap();
    let crypto = Arc::new(Crypto::new(&[9; 32], &[8; 32]).unwrap());
    let app = app_for(pool, crypto.clone());

    let manager = token(&admin, &crypto, COMPANY, ADMIN).await;
    let role = request(
        &app,
        Method::POST,
        "/api/v1/roles",
        &manager,
        COMPANY,
        json!({"role_code":"QA_WORKER", "role_name":"Fixture operator"}),
        StatusCode::CREATED,
    )
    .await;
    let role_id = role["role_id"].as_str().unwrap();
    let matrix_path = format!("/api/v1/roles/{role_id}/permissions");
    let mut create = json!({
        "username":"qa_rbac_user", "full_name":"Fixture user", "password":"fixture-only-recovery-20261208",
        "email":"test@example.test", "role_assignments":[{"company_id":COMPANY, "role_id":role_id}]
    });
    create["role_assignments"][0]["company_id"] = json!(OTHER);
    request(
        &app,
        Method::POST,
        "/api/v1/users",
        &manager,
        COMPANY,
        create.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    create["role_assignments"][0]["company_id"] = json!(COMPANY);
    let created = request(
        &app,
        Method::POST,
        "/api/v1/users",
        &manager,
        COMPANY,
        create,
        StatusCode::CREATED,
    )
    .await;
    let user_id: Uuid = created["user_id"].as_str().unwrap().parse().unwrap();
    assert!(created.get("password_hash").is_none());
    let has_hash: bool = sqlx::query_scalar(
        "SELECT backup_password_hash LIKE '$argon2id$%' FROM public.dat_user WHERE id = $1",
    )
    .bind(user_id)
    .fetch_one(&admin)
    .await
    .unwrap();
    assert!(has_hash);

    let worker = token(&admin, &crypto, COMPANY, user_id).await;
    request(
        &app,
        Method::GET,
        "/api/v1/users",
        &worker,
        COMPANY,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::GET,
        "/api/v1/users",
        &manager,
        OTHER,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;

    let sm01: Uuid = sqlx::query_scalar(
        "SELECT sub_module_id FROM public.dat_sub_module WHERE sub_code = 'SM01'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    let sm02: Uuid = sqlx::query_scalar(
        "SELECT sub_module_id FROM public.dat_sub_module WHERE sub_code = 'SM02'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();

    request(
        &app,
        Method::PUT,
        &matrix_path,
        &manager,
        COMPANY,
        json!({"permissions":[flags(sm01, false, false), flags(sm02, true, false)]}),
        StatusCode::OK,
    )
    .await;
    let mut invalid_row = flags(Uuid::new_v4(), false, false);
    invalid_row["can_view"] = json!(false);
    request(
        &app,
        Method::PUT,
        &matrix_path,
        &manager,
        COMPANY,
        json!({"permissions":[invalid_row]}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let page = request(
        &app,
        Method::GET,
        &format!("/api/v1/users?role_id={role_id}&status=ACTIVE&page_size=1"),
        &worker,
        COMPANY,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["user_id"], json!(user_id));
    let user_path = format!("/api/v1/users/{user_id}");
    request(
        &app,
        Method::PUT,
        &user_path,
        &worker,
        COMPANY,
        json!({"full_name":"cannot update with view permission"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::PUT,
        &matrix_path,
        &worker,
        COMPANY,
        json!({"permissions":[flags(sm01, false, true), flags(sm02, true, false)]}),
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::PUT,
        &format!("/api/v1/users/{ADMIN}"),
        &manager,
        COMPANY,
        json!({"full_name":"cannot overwrite a shared profile"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    let global: Uuid = sqlx::query_scalar(
        "SELECT id FROM public.dat_role WHERE company_id IS NULL AND code = 'AUDITOR'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    request(
        &app,
        Method::PUT,
        &format!("/api/v1/roles/{global}/permissions"),
        &manager,
        COMPANY,
        json!({"permissions":[]}),
        StatusCode::FORBIDDEN,
    )
    .await;

    let other_role: Uuid = sqlx::query_scalar(
        "SELECT id FROM public.dat_role WHERE company_id = $1 AND code = 'ROLE_COMPANY_ADMIN'",
    )
    .bind(OTHER)
    .fetch_one(&admin)
    .await
    .unwrap();
    request(
        &app,
        Method::GET,
        &format!("/api/v1/roles/{other_role}/permissions"),
        &manager,
        COMPANY,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        &app,
        Method::GET,
        &matrix_path,
        &manager,
        COMPANY,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    request(
        &app,
        Method::GET,
        "/api/v1/roles",
        &manager,
        COMPANY,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let updated = request(
        &app,
        Method::PUT,
        &user_path,
        &manager,
        COMPANY,
        json!({"full_name":"Updated fixture", "email":null}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(updated["full_name"], "Updated fixture");
    assert!(updated["email"].is_null());

    // The same JWT is denied on the next request after the matrix is removed.
    request(
        &app,
        Method::PUT,
        &matrix_path,
        &manager,
        COMPANY,
        json!({"permissions":[]}),
        StatusCode::OK,
    )
    .await;
    request(
        &app,
        Method::GET,
        "/api/v1/users",
        &worker,
        COMPANY,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::DELETE,
        &user_path,
        &manager,
        COMPANY,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    request(
        &app,
        Method::PUT,
        &user_path,
        &manager,
        COMPANY,
        json!({"full_name":"removed member"}),
        StatusCode::NOT_FOUND,
    )
    .await;
}
