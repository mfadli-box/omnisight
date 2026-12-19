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
            roles: vec!["SA".into()],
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
        (Method::GET, format!("/api/v1/users/{ADMIN}/area-access")),
        (Method::PATCH, format!("/api/v1/users/{ADMIN}/area-access")),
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
        "SELECT local_password_hash LIKE '$argon2id$%' FROM public.dat_user WHERE id = $1",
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
        "SELECT id FROM public.dat_role WHERE company_id IS NULL AND code = 'CA'",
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

#[tokio::test]
#[ignore = "Jalankan melalui osc_docs/test_guard/area_access.py pada PostgreSQL sementara"]
async fn area_access_delegation() {
    let admin = PgPool::connect(&env::var("RBAC_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let pool = PgPool::connect(&env::var("RBAC_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let crypto = Arc::new(Crypto::new(&[9; 32], &[8; 32]).unwrap());
    let app = app_for(pool.clone(), crypto.clone());
    sqlx::raw_sql("
        INSERT INTO dat_company(id,code,name) VALUES
          ('11111111-1111-1111-1111-111111111111','QA1','Perusahaan A'),
          ('22222222-2222-2222-2222-222222222222','QA2','Perusahaan B');
        INSERT INTO dat_area(company_id,code,name,is_active)
          SELECT c.id,v.code,v.code,v.code <> 'D' FROM dat_company c
          CROSS JOIN (VALUES ('A'),('B'),('C'),('D')) v(code);
        INSERT INTO dat_user(username,display_name) VALUES
          ('manager','Manager'),('worker','Worker'),('outside','Outside'),('sa','SA');
        INSERT INTO trx_user_company_access(user_id,company_id)
          SELECT u.id,c.id FROM dat_user u CROSS JOIN dat_company c
          WHERE (u.username IN ('manager','worker','sa') AND c.code='QA1')
             OR (u.username IN ('outside','worker') AND c.code='QA2');
        INSERT INTO dat_role(company_id,code,name) SELECT id,'DELEGATE','Delegasi' FROM dat_company WHERE code='QA1';
        INSERT INTO trx_role_permission(role_id,sub_module_id,can_view,can_update)
          SELECT r.id,m.sub_module_id,true,true FROM dat_role r CROSS JOIN dat_sub_module m
          WHERE r.code='DELEGATE' AND m.sub_code IN ('SM01','SM04');
        INSERT INTO trx_user_company_role(user_id,company_id,role_id,platform_scope)
          SELECT u.id,c.id,r.id,u.username='sa' FROM dat_user u CROSS JOIN dat_company c CROSS JOIN dat_role r
          WHERE c.code='QA1' AND ((u.username='manager' AND r.code='DELEGATE') OR (u.username='sa' AND r.code='SA'));
        INSERT INTO trx_user_area_access(user_id,company_id,area_id)
          SELECT u.id,a.company_id,a.id FROM dat_user u CROSS JOIN dat_area a JOIN dat_company c ON c.id=a.company_id
          WHERE (u.username='manager' AND c.code='QA1' AND a.code IN ('A','B','D'))
             OR (u.username='worker' AND a.code='C');
        UPDATE dat_user SET primary_company_id=a.company_id,primary_area_id=a.id
          FROM dat_area a JOIN dat_company c ON c.id=a.company_id
          WHERE username='worker' AND c.code='QA1' AND a.code='A';
    ").execute(&admin).await.unwrap();
    let users: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM dat_user WHERE username IN ('manager','outside','sa','worker') ORDER BY username")
        .fetch_all(&admin).await.unwrap();
    let [manager, outside, sa, worker] = users[..] else {
        panic!()
    };
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM dat_area ORDER BY company_id,code")
        .fetch_all(&admin)
        .await
        .unwrap();
    let key = token(&admin, &crypto, COMPANY, manager).await;
    let sa_key = token(&admin, &crypto, COMPANY, sa).await;
    let path = format!("/api/v1/users/{worker}/area-access");
    let ca: Uuid =
        sqlx::query_scalar("SELECT id FROM dat_role WHERE code='CA' AND company_id IS NULL")
            .fetch_one(&admin)
            .await
            .unwrap();
    request(
        &app,
        Method::PUT,
        &format!("/api/v1/users/{manager}"),
        &key,
        COMPANY,
        json!({"role_assignments":[{"company_id":COMPANY,"role_id":ca}]}),
        StatusCode::FORBIDDEN,
    )
    .await;
    let options = request(
        &app,
        Method::GET,
        "/api/v1/users/options",
        &key,
        COMPANY,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(options["can_manage_area_access"], true);
    assert_eq!(options["actor_id"], manager.to_string());
    let list = request(
        &app,
        Method::GET,
        &path,
        &key,
        COMPANY,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[0]["assigned"], false);
    assert_eq!(list[1]["code"], "B");
    let all = request(
        &app,
        Method::GET,
        &path,
        &sa_key,
        COMPANY,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(all.as_array().unwrap().len(), 3);
    assert_eq!(all[2]["assigned"], true);
    let update = json!({"add":[ids[0],ids[1]],"remove":[]});
    for (target, status) in [
        (manager, StatusCode::FORBIDDEN),
        (outside, StatusCode::NOT_FOUND),
        (sa, StatusCode::FORBIDDEN),
    ] {
        request(
            &app,
            Method::PATCH,
            &format!("/api/v1/users/{target}/area-access"),
            &key,
            COMPANY,
            update.clone(),
            status,
        )
        .await;
    }
    request(
        &app,
        Method::PATCH,
        &path,
        &key,
        OTHER,
        update.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    for id in &ids[2..5] {
        request(
            &app,
            Method::PATCH,
            &path,
            &key,
            COMPANY,
            json!({"add":[ids[0],id],"remove":[]}),
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    request(
        &app,
        Method::PATCH,
        &path,
        &key,
        COMPANY,
        json!({"add":[ids[0]],"remove":[ids[0]]}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    request(
        &app,
        Method::PATCH,
        &path,
        &key,
        COMPANY,
        update.clone(),
        StatusCode::NO_CONTENT,
    )
    .await;
    request(
        &app,
        Method::PATCH,
        &path,
        &key,
        COMPANY,
        update,
        StatusCode::CONFLICT,
    )
    .await;
    request(
        &app,
        Method::PATCH,
        &path,
        &key,
        COMPANY,
        json!({"add":[],"remove":[ids[2]]}),
        StatusCode::FORBIDDEN,
    )
    .await;
    let revoke = json!({"add":[],"remove":[ids[0],ids[1]]});
    request(
        &app,
        Method::PATCH,
        &path,
        &key,
        COMPANY,
        revoke.clone(),
        StatusCode::NO_CONTENT,
    )
    .await;
    sqlx::query("UPDATE trx_role_permission SET can_update=false WHERE role_id=(SELECT id FROM dat_role WHERE code='DELEGATE') AND sub_module_id=(SELECT sub_module_id FROM dat_sub_module WHERE sub_code='SM04')").execute(&admin).await.unwrap();
    request(
        &app,
        Method::PATCH,
        &path,
        &key,
        COMPANY,
        json!({"add":[ids[0]],"remove":[]}),
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::GET,
        &path,
        &key,
        COMPANY,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let actual: Vec<Uuid> = sqlx::query_scalar(
        "SELECT area_id FROM trx_user_area_access WHERE user_id=$1 ORDER BY company_id",
    )
    .bind(worker)
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(actual, vec![ids[2], ids[6]]);
    let logs: i64 = sqlx::query_scalar("SELECT count(*) FROM log_audit_trail WHERE user_id=$1 AND company_id=$2 AND resource_id=$3 AND module_code='SM04' AND (jsonb_array_length(old_state->'area_ids')+jsonb_array_length(new_state->'area_ids'))=2")
        .bind(manager).bind(COMPANY).bind(worker.to_string()).fetch_one(&admin).await.unwrap();
    assert_eq!(logs, 2);
    check_store_scope(&admin, pool, crypto, worker, &sa_key, &ids).await;
}

async fn check_store_scope(
    admin: &PgPool,
    pool: PgPool,
    crypto: Arc<Crypto>,
    worker: Uuid,
    sa_key: &str,
    ids: &[Uuid],
) {
    use osc_rest::modules::cmdb::repository::CmdbRepository;
    let users = app_for(pool.clone(), crypto.clone());
    let access = format!("/api/v1/users/{worker}/area-access");
    let app =
        crate::cmdb_tests::app_for(pool.clone(), crypto.clone(), Arc::new(CmdbRepository(pool)));
    let key = token(admin, &crypto, COMPANY, worker).await;
    let stores = "/api/v1/cmdb/stores";
    let options = "/api/v1/cmdb/stores/options";
    sqlx::raw_sql("
      INSERT INTO dat_store(company_id,area_id,store_code,store_name)
        SELECT a.company_id,a.id,c.code||a.code,a.name FROM dat_area a JOIN dat_company c ON c.id=a.company_id WHERE a.code IN ('A','B');
      INSERT INTO trx_role_permission(role_id,sub_module_id,can_view,can_create,can_update)
        SELECT r.id,m.sub_module_id,true,true,true FROM dat_role r CROSS JOIN dat_sub_module m
        WHERE r.code='DELEGATE' AND m.sub_code='AM05';
      INSERT INTO trx_user_company_role(user_id,company_id,role_id)
        SELECT u.id,r.company_id,r.id FROM dat_user u CROSS JOIN dat_role r WHERE u.username='worker' AND r.code='DELEGATE';
    ").execute(admin).await.unwrap();
    let list = |token: &str| {
        let token = token.to_string();
        let router = app.clone();
        async move {
            request(
                &router,
                Method::GET,
                stores,
                &token,
                COMPANY,
                Value::Null,
                StatusCode::OK,
            )
            .await
        }
    };
    assert_eq!(list(sa_key).await["total"], 2);
    assert_eq!(list(&key).await["total"], 0);
    let body = json!({"store_code":"QA-NEW","store_name":"Toko Baru","area_id":ids[1]});
    request(
        &app,
        Method::POST,
        stores,
        &key,
        COMPANY,
        body.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    let blocked = sqlx::query("UPDATE dat_area SET code='HO' WHERE id=$1")
        .bind(ids[2])
        .execute(admin)
        .await
        .unwrap_err();
    assert_eq!(
        blocked.as_database_error().unwrap().code().as_deref(),
        Some("42501")
    );
    for (code, expected) in [("QA2-HO", 0), ("HO", 2), ("QA1-HO", 2)] {
        request(
            &users,
            Method::PATCH,
            &access,
            sa_key,
            COMPANY,
            json!({"add":[],"remove":[ids[2]]}),
            StatusCode::NO_CONTENT,
        )
        .await;
        sqlx::query("UPDATE dat_area SET code=$1 WHERE id=$2")
            .bind(code)
            .bind(ids[2])
            .execute(admin)
            .await
            .unwrap();
        let choices = request(
            &users,
            Method::GET,
            &access,
            sa_key,
            COMPANY,
            Value::Null,
            StatusCode::OK,
        )
        .await;
        assert_eq!(choices[2]["all_stores"], expected == 2);
        request(
            &users,
            Method::PATCH,
            &access,
            sa_key,
            COMPANY,
            json!({"add":[ids[2]],"remove":[]}),
            StatusCode::NO_CONTENT,
        )
        .await;
        assert_eq!(list(&key).await["total"], expected);
    }
    let data = request(
        &app,
        Method::GET,
        options,
        &key,
        COMPANY,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(data["areas"].as_array().unwrap().len(), 4);
    assert_eq!(data["can_export"], false);
    request(
        &app,
        Method::GET,
        "/api/v1/cmdb/stores/QA1A",
        &key,
        COMPANY,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    request(
        &app,
        Method::POST,
        stores,
        &key,
        COMPANY,
        body,
        StatusCode::CREATED,
    )
    .await;
    request(
        &app,
        Method::PUT,
        "/api/v1/cmdb/stores/QA-NEW",
        &key,
        COMPANY,
        json!({"area_id":ids[0]}),
        StatusCode::OK,
    )
    .await;
    request(
        &app,
        Method::PUT,
        "/api/v1/cmdb/stores/QA-NEW",
        &key,
        COMPANY,
        json!({"area_id":ids[4]}),
        StatusCode::FORBIDDEN,
    )
    .await;
    sqlx::query("UPDATE dat_area SET is_active=false WHERE id=$1")
        .bind(ids[2])
        .execute(admin)
        .await
        .unwrap();
    assert_eq!(list(&key).await["total"], 0);
    sqlx::query("INSERT INTO trx_user_company_role(user_id,company_id,role_id) SELECT $1,$2,id FROM dat_role WHERE code='CA' AND company_id IS NULL").bind(worker).bind(COMPANY).execute(admin).await.unwrap();
    assert_eq!(list(&key).await["total"], 3);
    sqlx::query("UPDATE trx_role_permission SET can_update=false WHERE role_id=(SELECT id FROM dat_role WHERE code='DELEGATE') AND sub_module_id=(SELECT sub_module_id FROM dat_sub_module WHERE sub_code='AM05')").execute(admin).await.unwrap();
    request(
        &app,
        Method::PUT,
        "/api/v1/cmdb/stores/QA-NEW",
        &key,
        COMPANY,
        json!({"area_id":ids[1]}),
        StatusCode::FORBIDDEN,
    )
    .await;
}
