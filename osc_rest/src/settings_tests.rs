use std::{env, sync::Arc};

use axum::{
    http::{Method, StatusCode},
    Router,
};
use chrono::DateTime;
use osc_rest::{
    application::{
        rbac::RbacService, use_cases::settings::SettingsService, AuthService, Security, TokenKind,
    },
    domain::entities::rbac::RbacError,
    infrastructure::{
        hris_client::HrisClientImpl,
        postgres::PgAuthRepository,
        repositories::{rbac_repo::RbacRepository, settings_repo::SettingsRepository},
        security::Crypto,
    },
    presentation::router::{rbac_router, settings_router},
};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::rbac_tests::{request, token};

const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const COMPANY_ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000002);
const AREAS: &str = "/api/v1/areas";
const COMPANIES: &str = "/api/v1/companies";

fn app_for(pool: PgPool, crypto: Arc<Crypto>, settings: Arc<SettingsRepository>) -> Router {
    let pg = Arc::new(PgAuthRepository(pool.clone()));
    let rbac = Arc::new(RbacService {
        store: Arc::new(RbacRepository(pool)),
        passwords: crypto.clone(),
    });
    let auth = Arc::new(AuthService {
        users: pg.clone(),
        sessions: pg.clone(),
        audit: pg,
        security: crypto,
        hris: Arc::new(HrisClientImpl::new(["hris.example.test".into()])),
    });
    settings_router(
        auth.clone(),
        rbac.clone(),
        Arc::new(SettingsService {
            store: settings,
            hris: auth.hris.clone(),
        }),
    )
    .merge(rbac_router(auth, rbac))
}

fn timestamp_increased(before: &Value, after: &Value) {
    let updated = |record: &Value| {
        DateTime::parse_from_rfc3339(record["updated_at"].as_str().unwrap()).unwrap()
    };
    assert!(updated(after) > updated(before));
    assert_eq!(after["created_at"], before["created_at"]);
}

#[tokio::test]
async fn settings_rejects_invalid_sessions() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://127.0.0.1/unused")
        .unwrap();
    let app = app_for(
        pool.clone(),
        Arc::new(Crypto::new(&[9; 32], &[8; 32]).unwrap()),
        Arc::new(SettingsRepository(pool)),
    );
    for (method, url) in [
        (Method::GET, COMPANIES.into()),
        (Method::POST, COMPANIES.into()),
        (Method::PUT, format!("{COMPANIES}/{HQ}")),
        (Method::GET, AREAS.into()),
        (Method::POST, AREAS.into()),
        (Method::PUT, format!("{AREAS}/{HQ}")),
    ] {
        request(
            &app,
            method,
            &url,
            "invalid",
            HQ,
            Value::Null,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL Settings fixture including seed BAL0001"]
async fn settings_postgres_enforces_scope_and_admin_role() {
    let admin = PgPool::connect(&env::var("SETTINGS_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let runtime = PgPool::connect(&env::var("SETTINGS_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let crypto = Arc::new(Crypto::new(&[9; 32], &[8; 32]).unwrap());
    let repo = Arc::new(SettingsRepository(runtime.clone()));
    let app = app_for(runtime, crypto.clone(), repo.clone());
    let platform = token(&admin, &crypto, HQ, ADMIN).await;
    // Fixture menaruh SUPER_ADMIN di klaim token, termasuk bagi Company Admin.
    let company_manager = token(&admin, &crypto, WEST, COMPANY_ADMIN).await;
    let hq_area: Uuid = sqlx::query_scalar(
        "SELECT id FROM public.dat_area WHERE company_id=$1 AND code='AREA-HQ-DC'",
    )
    .bind(HQ)
    .fetch_one(&admin)
    .await
    .unwrap();
    let operational_area: Uuid =
        sqlx::query_scalar("SELECT area_id FROM public.dat_store WHERE store_code='BAL0001'")
            .fetch_one(&admin)
            .await
            .unwrap();

    let global = request(
        &app,
        Method::GET,
        COMPANIES,
        &platform,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(global
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["company_id"] == json!(WEST)));
    let scoped = request(
        &app,
        Method::GET,
        &format!("{COMPANIES}?include_inactive=true"),
        &company_manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(scoped.as_array().unwrap().len(), 1);
    assert_eq!(scoped[0]["company_id"], json!(WEST));
    let options = format!("{COMPANIES}/options");
    let platform_options = request(
        &app,
        Method::GET,
        &options,
        &platform,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(platform_options["can_create_company"], true);
    assert_eq!(platform_options["can_update_company"], true);
    assert_eq!(platform_options["can_export"], true);
    let tenant_options = request(
        &app,
        Method::GET,
        &options,
        &company_manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(tenant_options["can_create_company"], false);
    assert_eq!(tenant_options["can_update_company"], false);
    assert_eq!(tenant_options["can_create_area"], true);
    assert_eq!(tenant_options["can_update_area"], true);
    assert_eq!(tenant_options["can_export"], false);
    request(
        &app,
        Method::GET,
        AREAS,
        &company_manager,
        HQ,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    let page = request(
        &app,
        Method::GET,
        &format!("{AREAS}?q=jakarta&page_size=1"),
        &company_manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["company_id"], json!(WEST));
    request(
        &app,
        Method::PUT,
        &format!("{AREAS}/{hq_area}"),
        &company_manager,
        WEST,
        json!({"area_name":"ditolak"}),
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        &app,
        Method::PUT,
        &format!("{AREAS}/{operational_area}"),
        &company_manager,
        WEST,
        json!({"is_active":false}),
        StatusCode::CONFLICT,
    )
    .await;

    let area = request(
        &app,
        Method::POST,
        AREAS,
        &company_manager,
        WEST,
        json!({"area_code":"qa-west", "area_name":"Area Settings QA"}),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(area["area_code"], "QA-WEST");
    let area_id: Uuid = serde_json::from_value(area["area_id"].clone()).unwrap();
    let updated = request(
        &app,
        Method::PUT,
        &format!("{AREAS}/{area_id}"),
        &company_manager,
        WEST,
        json!({"area_name":"Nama area baru", "is_active":false}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(updated["area_name"], "Nama area baru");
    assert_eq!(updated["is_active"], false);
    let inactive_areas = request(
        &app,
        Method::GET,
        &format!("{AREAS}?code=qa&name=baru&is_active=false&sort=area_name&desc=true"),
        &company_manager,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(inactive_areas["total"], 1);
    assert_eq!(inactive_areas["items"][0]["area_id"], json!(area_id));
    timestamp_increased(&area, &updated);

    let input = json!({"company_code":"qa-org", "company_name":"Perusahaan Settings QA"});
    request(
        &app,
        Method::POST,
        COMPANIES,
        &company_manager,
        WEST,
        input.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    // Peran dengan nama lama juga tidak memberi hak global lintas tenant.
    sqlx::query("INSERT INTO public.trx_user_company_role (user_id,company_id,role_id)
                  SELECT $1,$2,id FROM public.dat_role WHERE company_id=$2 AND code='ROLE_SUPER_ADMIN'")
        .bind(COMPANY_ADMIN).bind(WEST).execute(&admin).await.unwrap();
    request(
        &app,
        Method::PUT,
        &format!("{COMPANIES}/{WEST}"),
        &company_manager,
        WEST,
        json!({"company_name":"ditolak"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    let global_role: Uuid = sqlx::query_scalar(
        "SELECT id FROM public.dat_role WHERE company_id IS NULL AND code='SUPER_ADMIN'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    request(&app, Method::POST, "/api/v1/users", &company_manager, WEST, json!({
        "username":"settings-qa-blocked", "full_name":"Role global dibatasi", "role_assignments":[{"company_id":WEST,"role_id":global_role}],
    }), StatusCode::FORBIDDEN).await;
    sqlx::query(
        "DELETE FROM public.trx_user_company_role
        WHERE user_id=$1 AND company_id=$2 AND role_id=(
            SELECT id FROM public.dat_role WHERE company_id=$2 AND code='ROLE_SUPER_ADMIN'
        )",
    )
    .bind(COMPANY_ADMIN)
    .bind(WEST)
    .execute(&admin)
    .await
    .unwrap();

    let company = request(
        &app,
        Method::POST,
        COMPANIES,
        &platform,
        HQ,
        input,
        StatusCode::CREATED,
    )
    .await;
    let company_id: Uuid = serde_json::from_value(company["company_id"].clone()).unwrap();
    assert_eq!(company["company_code"], "QA-ORG");
    let new_tenant = token(&admin, &crypto, company_id, ADMIN).await;
    request(
        &app,
        Method::GET,
        AREAS,
        &new_tenant,
        company_id,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let path = format!("{COMPANIES}/{company_id}");
    request(
        &app,
        Method::PUT,
        &path,
        &platform,
        HQ,
        json!({"hris_link":"https://other.example.test/auth"}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let changed = request(
        &app,
        Method::PUT,
        &path,
        &platform,
        HQ,
        json!({"company_name":"Nama tenant baru", "hris_link":"https://hris.example.test/auth"}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(changed["hris_link"], "https://hris.example.test/auth");
    assert_eq!(changed["company_name"], "Nama tenant baru");
    timestamp_increased(&company, &changed);

    let inactive = request(
        &app,
        Method::PUT,
        &path,
        &platform,
        HQ,
        json!({"is_active":false,"hris_link":null}),
        StatusCode::OK,
    )
    .await;
    assert!(inactive["hris_link"].is_null());
    for (uri, expected) in [
        (COMPANIES.to_owned(), false),
        (format!("{COMPANIES}?include_inactive=true"), true),
    ] {
        let rows = request(
            &app,
            Method::GET,
            &uri,
            &platform,
            HQ,
            Value::Null,
            StatusCode::OK,
        )
        .await;
        assert_eq!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|row| row["company_id"] == json!(company_id)),
            expected
        );
    }
    request(
        &app,
        Method::GET,
        AREAS,
        &new_tenant,
        company_id,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    let active = request(
        &app,
        Method::GET,
        COMPANIES,
        &platform,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert!(active
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["company_id"] != json!(company_id)));
    request(
        &app,
        Method::PUT,
        &path,
        &platform,
        HQ,
        json!({"is_active":true}),
        StatusCode::OK,
    )
    .await;
    request(
        &app,
        Method::GET,
        AREAS,
        &new_tenant,
        company_id,
        Value::Null,
        StatusCode::UNAUTHORIZED,
    )
    .await;

    let hq_actor = crypto
        .decode(&platform, TokenKind::Access)
        .unwrap()
        .session();
    assert!(matches!(
        repo.delete_company(hq_actor, company_id).await,
        Err(RbacError::Conflict)
    ));
    let west_platform = token(&admin, &crypto, WEST, ADMIN).await;
    let west_actor = crypto
        .decode(&west_platform, TokenKind::Access)
        .unwrap()
        .session();
    assert!(matches!(
        repo.delete_area(west_actor, operational_area).await,
        Err(RbacError::Conflict)
    ));
    repo.delete_area(west_actor, area_id).await.unwrap();
}
