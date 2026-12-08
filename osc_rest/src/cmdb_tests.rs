use std::{env, sync::Arc};

use axum::{
    http::{Method, StatusCode},
    Router,
};
use osc_rest::{
    application::{
        rbac::RbacService, use_cases::cmdb::CmdbService, AuthService, Security, TokenKind,
    },
    domain::entities::cmdb::{AssetStatus, ServerInput, SubnetInput},
    infrastructure::{
        hris_client::HrisClientImpl,
        postgres::PgAuthRepository,
        repositories::{cmdb_repo::CmdbRepository, rbac_repo::RbacRepository},
        security::Crypto,
    },
    presentation::router::cmdb_router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::rbac_tests::{request, token};

const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const STORES: &str = "/api/v1/cmdb/stores";
const STORE_OPTIONS: &str = "/api/v1/cmdb/stores/options";
const MELASTI: &str = "/api/v1/cmdb/stores/BAL0001";
const SERVERS: &str = "/api/v1/cmdb/servers";
const IPAM: &str = "/api/v1/cmdb/ipam";

fn app_for(pool: PgPool, crypto: Arc<Crypto>, cmdb: Arc<CmdbRepository>) -> Router {
    let auth = Arc::new(PgAuthRepository(pool.clone()));
    cmdb_router(
        Arc::new(AuthService {
            users: auth.clone(),
            hris: Arc::new(HrisClientImpl::new(vec![])),
            audit: auth.clone(),
            sessions: auth,
            security: crypto.clone(),
        }),
        Arc::new(RbacService {
            store: Arc::new(RbacRepository(pool)),
            passwords: crypto,
        }),
        Arc::new(CmdbService(cmdb)),
    )
}

#[tokio::test]
async fn cmdb_requires_an_authenticated_session() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://127.0.0.1/unused")
        .unwrap();
    let app = app_for(
        pool.clone(),
        Arc::new(Crypto::new(&[9; 32], &[8; 32]).unwrap()),
        Arc::new(CmdbRepository(pool)),
    );
    for (method, url) in [
        (Method::GET, STORES),
        (Method::POST, STORES),
        (Method::GET, STORE_OPTIONS),
        (Method::GET, MELASTI),
        (Method::PUT, MELASTI),
        (Method::GET, SERVERS),
        (Method::GET, IPAM),
    ] {
        request(
            &app,
            method,
            url,
            "invalid",
            WEST,
            Value::Null,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database with CMDB schema and sample seed"]
async fn cmdb_postgres_enforces_tenant_area_and_action_scope() {
    let admin = PgPool::connect(&env::var("CMDB_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let pool = PgPool::connect(&env::var("CMDB_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let crypto = Arc::new(Crypto::new(&[9; 32], &[8; 32]).unwrap());
    let repo = Arc::new(CmdbRepository(pool.clone()));
    let app = app_for(pool, crypto.clone(), repo.clone());

    let manager_id: Uuid =
        sqlx::query_scalar("SELECT id FROM public.dat_user WHERE username = 'superadmin'")
            .fetch_one(&admin)
            .await
            .unwrap();
    let viewer_id: Uuid =
        sqlx::query_scalar("SELECT id FROM public.dat_user WHERE username = 'admin.west'")
            .fetch_one(&admin)
            .await
            .unwrap();
    let area: Uuid = sqlx::query_scalar(
        "SELECT id FROM public.dat_area WHERE company_id = $1 AND code = 'CKU-BAL'",
    )
    .bind(WEST)
    .fetch_one(&admin)
    .await
    .unwrap();
    let other_area: Uuid = sqlx::query_scalar(
        "SELECT id FROM public.dat_area WHERE company_id = $1 AND code = 'AREA-JKT-STORE'",
    )
    .bind(WEST)
    .fetch_one(&admin)
    .await
    .unwrap();
    let manager = token(&admin, &crypto, WEST, manager_id).await;
    let viewer = token(&admin, &crypto, WEST, viewer_id).await;
    let company_hq = token(&admin, &crypto, HQ, manager_id).await;

    request(
        &app,
        Method::GET,
        MELASTI,
        &manager,
        HQ,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::GET,
        MELASTI,
        &company_hq,
        HQ,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        &app,
        Method::GET,
        MELASTI,
        &viewer,
        WEST,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::GET,
        MELASTI,
        &manager,
        WEST,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    sqlx::query("INSERT INTO public.trx_user_area_access (user_id, company_id, area_id) VALUES ($1,$2,$3),($4,$2,$3)")
        .bind(manager_id).bind(WEST).bind(area).bind(viewer_id).execute(&admin).await.unwrap();
    sqlx::query(
        "INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view)
        SELECT r.id, m.sub_module_id, true FROM public.dat_role r CROSS JOIN public.dat_sub_module m
        WHERE r.company_id = $1 AND r.code = 'ROLE_COMPANY_ADMIN' AND m.sub_code = 'CMDB02'",
    )
    .bind(WEST)
    .execute(&admin)
    .await
    .unwrap();

    let details = request(
        &app,
        Method::GET,
        MELASTI,
        &manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(details["store_name"], "CK MELASTI");
    assert_eq!(details["area_code"], "CKU-BAL");
    assert_eq!(details["ip_address"], "172.18.21.8");
    assert_eq!(details["pos"].as_array().unwrap().len(), 3);
    assert_eq!(details["accounts"].as_array().unwrap().len(), 4);
    assert_eq!(details["edc"].as_array().unwrap().len(), 3);
    assert_eq!(details["digisign"]["pc_model"], "BMax");
    assert_eq!(details["digisign"]["tv_units"].as_array().unwrap().len(), 2);
    assert!(!details.to_string().contains("password"));
    let options = request(
        &app,
        Method::GET,
        STORE_OPTIONS,
        &manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(options["areas"].as_array().unwrap().len(), 1);
    assert_eq!(options["areas"][0]["id"], area.to_string());
    assert_eq!(options["can_create"], true);
    assert_eq!(options["can_export_digisign"], true);
    let viewer_options = request(
        &app,
        Method::GET,
        STORE_OPTIONS,
        &viewer,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(viewer_options["areas"][0]["code"], "CKU-BAL");
    assert_eq!(viewer_options["can_create"], false);
    assert_eq!(viewer_options["can_update"], false);
    assert_eq!(viewer_options["can_export"], false);
    assert_eq!(viewer_options["can_export_digisign"], false);
    let viewer_details = request(
        &app,
        Method::GET,
        MELASTI,
        &viewer,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(viewer_details["digisign"].is_null());
    request(
        &app,
        Method::GET,
        SERVERS,
        &viewer,
        WEST,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::GET,
        IPAM,
        &viewer,
        WEST,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;

    let page = request(
        &app,
        Method::GET,
        &format!("{STORES}?area_id={area}&area_code=CKU-BAL&q=melasti&page_size=1"),
        &manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["store_code"], "BAL0001");
    let empty = request(
        &app,
        Method::GET,
        &format!("{STORES}?area_id={other_area}"),
        &manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(empty["total"], 0);
    request(
        &app,
        Method::GET,
        &format!("{STORES}?page=0"),
        &manager,
        WEST,
        Value::Null,
        StatusCode::BAD_REQUEST,
    )
    .await;

    let body = json!({"store_code":"CMDB-QA", "store_name":"Toko uji", "area_id":area,
        "ip_address":"192.0.2.12", "phone_number":"+620000"});
    request(
        &app,
        Method::POST,
        STORES,
        &viewer,
        WEST,
        body.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::POST,
        STORES,
        &manager,
        WEST,
        json!({"store_code":"CMDB-QA", "store_name":"Toko uji", "area_id":other_area}),
        StatusCode::FORBIDDEN,
    )
    .await;
    let created = request(
        &app,
        Method::POST,
        STORES,
        &manager,
        WEST,
        body,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(created["company_id"], WEST.to_string());
    let sorted = request(
        &app,
        Method::GET,
        &format!("{STORES}?sort=store_name&desc=true&page_size=1"),
        &manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(sorted["total"], 2);
    assert_eq!(sorted["items"][0]["store_code"], "CMDB-QA");
    let filtered = request(
        &app,
        Method::GET,
        &format!("{STORES}?store_name=melasti&sort=area_code"),
        &manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["items"][0]["store_code"], "BAL0001");
    let url = format!("{STORES}/CMDB-QA");
    request(
        &app,
        Method::PUT,
        &url,
        &viewer,
        WEST,
        json!({"status":"MAINTENANCE"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    let updated = request(
        &app,
        Method::PUT,
        &url,
        &manager,
        WEST,
        json!({"status":"MAINTENANCE", "phone_number":null}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(updated["status"], "MAINTENANCE");
    assert!(updated["phone_number"].is_null());
    assert_eq!(updated["ip_address"], "192.0.2.12");

    sqlx::query("UPDATE public.trx_role_permission p SET can_view = false, can_update = true
        FROM public.dat_role r, public.dat_sub_module m WHERE p.role_id = r.id AND p.sub_module_id = m.sub_module_id
          AND r.company_id = $1 AND r.code = 'ROLE_COMPANY_ADMIN' AND m.sub_code = 'CMDB02'")
        .bind(WEST).execute(&admin).await.unwrap();
    let redacted = request(
        &app,
        Method::PUT,
        &url,
        &viewer,
        WEST,
        json!({"status":"ONLINE"}),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(redacted.is_null());
    let current = request(
        &app,
        Method::GET,
        &url,
        &manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(current["status"], "ONLINE");

    let actor = crypto
        .decode(&manager, TokenKind::Access)
        .unwrap()
        .session();
    let server = |hostname: &str| ServerInput {
        hostname: hostname.into(),
        ip_address: "192.0.2.15".parse().unwrap(),
        os_name: None,
        location: None,
        status: AssetStatus::Online,
    };
    let subnet = |description: &str| SubnetInput {
        area_id: area,
        store_code: Some("BAL0001".into()),
        subnet: "192.0.2.0/24".into(),
        gateway: Some("192.0.2.1".parse().unwrap()),
        vlan_id: Some(100),
        description: Some(description.into()),
    };
    let server_id = repo
        .create_server(actor, server("fixture-host"))
        .await
        .unwrap();
    let subnet_id = repo
        .create_subnet(actor, subnet("fixture subnet"))
        .await
        .unwrap();
    repo.update_server(actor, server_id, server("fixture-host-updated"))
        .await
        .unwrap();
    repo.update_subnet(actor, subnet_id, subnet("subnet updated"))
        .await
        .unwrap();
    let server_list = request(
        &app,
        Method::GET,
        SERVERS,
        &manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(server_list[0]["hostname"], "fixture-host-updated");
    let subnet_list = request(
        &app,
        Method::GET,
        IPAM,
        &manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(subnet_list[0]["description"], "subnet updated");
    assert_eq!(subnet_list[0]["subnet"], "192.0.2.0/24");
    repo.delete_server(actor, server_id).await.unwrap();
    repo.delete_subnet(actor, subnet_id).await.unwrap();
    repo.delete_store(actor, "CMDB-QA").await.unwrap();
    request(
        &app,
        Method::GET,
        &url,
        &manager,
        WEST,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;

    let audit_clean: bool = sqlx::query_scalar("SELECT count(*) > 0 AND bool_and(payload->'request' = 'null'::jsonb
        AND payload->'response' = 'null'::jsonb) FROM public.log_activity WHERE payload->>'route' LIKE '/api/v1/cmdb/%'")
        .fetch_one(&admin).await.unwrap();
    assert!(audit_clean);
}
