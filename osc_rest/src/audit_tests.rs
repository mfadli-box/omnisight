use std::{env, sync::Arc, time::Duration};

use axum::{
    http::{Method, StatusCode},
    Router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::rbac_tests::{request, token};
use osc_rest::{
    application::{
        rbac::RbacService,
        use_cases::{
            audit::{json_delta, AuditService},
            settings::SettingsService,
        },
        AuthService,
    },
    infrastructure::{
        hris_client::HrisClientImpl,
        middleware::audit::AuditQueue,
        postgres::PgAuthRepository,
        repositories::{
            audit_repo::AuditRepository, rbac_repo::RbacRepository,
            settings_repo::SettingsRepository,
        },
        security::Crypto,
    },
    modules::cmdb::{cmdb_router, repository::CmdbRepository, service::CmdbService},
    presentation::{
        self,
        router::{audit_router, rbac_router, settings_router},
    },
};

#[test]
fn audit_json_delta_distinguishes_null_missing_escapes_and_arrays() {
    let old = json!({"object": {"a~/b": 1, "removed": null}, "list": [1], "same": true});
    let new = json!({"object": {"a~/b": 2, "added": null}, "list": [2], "same": true});
    assert_eq!(
        serde_json::to_value(json_delta(Some(&old), Some(&new))).unwrap(),
        json!([
            {"path":"/list","old_value":[1],"new_value":[2]},
            {"path":"/object/added","new_value":null},
            {"path":"/object/a~0~1b","old_value":1,"new_value":2},
            {"path":"/object/removed","old_value":null}
        ])
    );
    assert!(json_delta(Some(&old), Some(&old)).is_empty());
    assert_eq!(
        serde_json::to_value(json_delta(None, Some(&old))).unwrap(),
        json!([{"path":"","new_value":old}])
    );
}

const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const LOCAL_ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000002);

async fn get(app: &Router, path: &str, token: &str, company: Uuid, expected: StatusCode) -> Value {
    request(
        app,
        Method::GET,
        path,
        token,
        company,
        Value::Null,
        expected,
    )
    .await
}

#[tokio::test]
#[ignore = "requires an isolated migrated PostgreSQL 16+ fixture"]
async fn audit_rest_filters_rbac_and_worker_persistence() {
    let admin =
        PgPool::connect(&env::var("AUDIT_TEST_ADMIN_URL").expect("isolated fixture admin URL"))
            .await
            .unwrap();
    let runtime = PgPool::connect(
        &env::var("AUDIT_TEST_DATABASE_URL").expect("isolated fixture runtime URL"),
    )
    .await
    .unwrap();
    let crypto = Arc::new(Crypto::new(&[9; 32], &[8; 32]).unwrap());
    let hq_token = token(&admin, &crypto, HQ, ADMIN).await;
    let west_token = token(&admin, &crypto, WEST, ADMIN).await;
    let logout_token = token(&admin, &crypto, HQ, ADMIN).await;
    let no_permission = token(&admin, &crypto, WEST, LOCAL_ADMIN).await;
    let login_repo = Arc::new(PgAuthRepository(runtime.clone()));
    let auth = Arc::new(AuthService {
        users: login_repo.clone(),
        hris: Arc::new(HrisClientImpl::new(vec![])),
        audit: login_repo.clone(),
        sessions: login_repo,
        security: crypto.clone(),
    });
    let rbac = Arc::new(RbacService {
        store: Arc::new(RbacRepository(runtime.clone())),
        passwords: crypto,
    });
    let audit_repo = Arc::new(AuditRepository(runtime.clone()));
    let reader = audit_router(
        auth.clone(),
        rbac.clone(),
        Arc::new(AuditService(audit_repo.clone())),
    );
    let (queue, worker) = AuditQueue::start(audit_repo, vec![]);
    let app = queue.layer(
        presentation::router(auth.clone())
            .merge(settings_router(
                auth.clone(),
                rbac.clone(),
                Arc::new(SettingsService {
                    store: Arc::new(SettingsRepository(runtime.clone())),
                    hris: auth.hris.clone(),
                }),
            ))
            .merge(rbac_router(auth.clone(), rbac.clone()))
            .merge(cmdb_router(
                auth,
                rbac,
                Arc::new(CmdbService(Arc::new(CmdbRepository(runtime.clone())))),
            )),
    );

    let unique_code = format!("AU{}", &Uuid::new_v4().simple().to_string()[..10]);
    let code = unique_code.to_ascii_uppercase();
    let area = request(
        &app,
        Method::POST,
        "/api/v1/areas",
        &hq_token,
        HQ,
        json!({"area_code":code,"area_name":"Audit fixture", "is_active":true}),
        StatusCode::CREATED,
    )
    .await;
    let id = area["area_id"].as_str().unwrap();
    let area_path = format!("/api/v1/areas/{id}");
    sqlx::query("INSERT INTO public.trx_user_area_access (user_id, company_id, area_id) VALUES ($1, $2, $3)")
        .bind(ADMIN).bind(HQ).bind(Uuid::parse_str(id).unwrap())
        .execute(&admin).await.unwrap();

    request(
        &app,
        Method::POST,
        "/api/v1/cmdb/stores",
        &hq_token,
        HQ,
        json!({"area_id":id,"store_code":code,"store_name":"Audit store","status":"ONLINE"}),
        StatusCode::CREATED,
    )
    .await;
    request(
        &app,
        Method::PUT,
        &format!("/api/v1/cmdb/stores/{code}"),
        &hq_token,
        HQ,
        json!({"status":"MAINTENANCE"}),
        StatusCode::OK,
    )
    .await;

    let mut lock = admin.begin().await.unwrap();
    sqlx::query("LOCK TABLE public.log_audit_trail IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    let response = tokio::time::timeout(
        Duration::from_millis(750),
        request(
            &app,
            Method::PUT,
            &area_path,
            &hq_token,
            HQ,
            json!({"area_name":"Updated audit fixture"}),
            StatusCode::OK,
        ),
    )
    .await
    .expect("HTTP response waited for the locked audit table");
    assert_eq!(response["area_name"], "Updated audit fixture");
    lock.rollback().await.unwrap();

    let role = request(
        &app,
        Method::POST,
        "/api/v1/roles",
        &hq_token,
        HQ,
        json!({"role_code":format!("ROLE_{code}"),"role_name":"Audit fixture"}),
        StatusCode::CREATED,
    )
    .await;
    let role_id = role["role_id"].as_str().unwrap();
    let login_user = format!("audit_{code}");
    let fixture_password = format!("Fixture-{}", Uuid::new_v4());
    let user = request(
        &app,
        Method::POST,
        "/api/v1/users",
        &hq_token,
        HQ,
        json!({"username":login_user, "full_name":"Audit fixture user", "password":fixture_password,
            "role_assignments":[{"company_id":HQ,"role_id":role_id}]}),
        StatusCode::CREATED,
    )
    .await;
    let logged_in = request(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        "",
        HQ,
        json!({"username":login_user,"company_id":HQ,"password":fixture_password}),
        StatusCode::OK,
    )
    .await;
    assert!(logged_in["access_token"].as_str().is_some());

    let user_path = format!("/api/v1/users/{}", user["user_id"].as_str().unwrap());
    request(
        &app,
        Method::PUT,
        &user_path,
        &hq_token,
        HQ,
        json!({"status":"SUSPENDED"}),
        StatusCode::OK,
    )
    .await;
    request(
        &app,
        Method::DELETE,
        &user_path,
        &hq_token,
        HQ,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;
    request(
        &app,
        Method::POST,
        "/api/v1/auth/logout",
        &logout_token,
        HQ,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;

    let role_path = format!("/api/v1/roles/{role_id}");
    request(
        &app,
        Method::PUT,
        &role_path,
        &hq_token,
        HQ,
        json!({"role_code":format!("ROLE_{code}"),"role_name":"Audit fixture updated"}),
        StatusCode::OK,
    )
    .await;
    request(
        &app,
        Method::DELETE,
        &role_path,
        &hq_token,
        HQ,
        Value::Null,
        StatusCode::NO_CONTENT,
    )
    .await;

    request(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        &hq_token,
        HQ,
        json!({"username":format!("missing_{code}"),"company_id":HQ}),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let west_area = request(
        &app,
        Method::POST,
        "/api/v1/areas",
        &west_token,
        WEST,
        json!({"area_code":code,"area_name":"Audit West fixture"}),
        StatusCode::CREATED,
    )
    .await;
    drop(app);
    tokio::time::timeout(Duration::from_secs(5), worker)
        .await
        .unwrap()
        .unwrap();

    let date = chrono::Utc::now().date_naive();
    let filter = format!("/api/v1/audit-trail?company_id={HQ}&user_id={ADMIN}&action_type=update&module_code=sm00&start_date={date}&end_date={date}&limit=100");
    let page = get(&reader, &filter, &hq_token, HQ, StatusCode::OK).await;
    let item = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["resource_id"] == id)
        .unwrap();
    assert_eq!(item["company_id"], HQ.to_string());
    assert_eq!(item["http_status"], 200);
    assert_eq!(item["old_state"]["area_name"], "Audit fixture");
    assert_eq!(item["new_state"]["area_name"], "Updated audit fixture");
    let detail_path = format!("/api/v1/audit-trail/{}", item["log_id"].as_str().unwrap());
    let detail = get(&reader, &detail_path, &hq_token, HQ, StatusCode::OK).await;
    assert_eq!(
        detail["diff"],
        json!([{"path":"/area_name","old_value":"Audit fixture","new_value":"Updated audit fixture"}])
    );

    let deleted = get(
        &reader,
        "/api/v1/audit-trail?action_type=DELETE&module_code=SM02",
        &hq_token,
        HQ,
        StatusCode::OK,
    )
    .await;
    assert!(deleted["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["resource_id"] == role_id
            && row["old_state"]["role_name"] == "Audit fixture updated"
            && row["new_state"].is_null()));
    let login = get(
        &reader,
        "/api/v1/audit-trail?action_type=LOGIN",
        &hq_token,
        HQ,
        StatusCode::OK,
    )
    .await;
    assert!(login["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["http_status"] == 401
            && row["user_id"].is_null()
            && row["old_state"].is_null()
            && row["new_state"].is_null()));
    assert!(login["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["http_status"] == 200
            && row["user_id"] == user["user_id"]
            && row["new_state"].is_null()));
    let executed = get(
        &reader,
        "/api/v1/audit-trail?action_type=EXECUTE",
        &hq_token,
        HQ,
        StatusCode::OK,
    )
    .await;
    assert!(executed["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["resource_id"] == "/api/v1/auth/logout"));
    let store_history = get(
        &reader,
        "/api/v1/audit-trail?action_type=UPDATE&module_code=AM05",
        &hq_token,
        HQ,
        StatusCode::OK,
    )
    .await;
    assert!(store_history["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["resource_id"] == code
            && row["old_state"]["status"] == "ONLINE"
            && row["new_state"]["status"] == "MAINTENANCE"));
    let user_history = get(
        &reader,
        "/api/v1/audit-trail?action_type=UPDATE&module_code=SM01",
        &hq_token,
        HQ,
        StatusCode::OK,
    )
    .await;
    assert!(user_history["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["resource_id"] == user["user_id"]
            && row["old_state"]["status"] == "ACTIVE"
            && row["new_state"]["status"] == "SUSPENDED"));
    assert!(!user_history.to_string().contains(&fixture_password));

    let first = get(
        &reader,
        "/api/v1/audit-trail?limit=1",
        &hq_token,
        HQ,
        StatusCode::OK,
    )
    .await;
    let second = get(
        &reader,
        "/api/v1/audit-trail?limit=1&page=2",
        &hq_token,
        HQ,
        StatusCode::OK,
    )
    .await;
    assert_eq!(first["total"], second["total"]);
    assert_ne!(first["items"][0]["log_id"], second["items"][0]["log_id"]);
    get(
        &reader,
        "/api/v1/audit-trail?limit=0",
        &hq_token,
        HQ,
        StatusCode::BAD_REQUEST,
    )
    .await;
    get(
        &reader,
        "/api/v1/audit-trail?start_date=2027-01-01&end_date=2026-01-01",
        &hq_token,
        HQ,
        StatusCode::BAD_REQUEST,
    )
    .await;
    get(&reader, &filter, &west_token, WEST, StatusCode::FORBIDDEN).await;
    get(
        &reader,
        &detail_path,
        &west_token,
        WEST,
        StatusCode::NOT_FOUND,
    )
    .await;
    get(
        &reader,
        "/api/v1/audit-trail",
        &hq_token,
        WEST,
        StatusCode::FORBIDDEN,
    )
    .await;
    get(
        &reader,
        "/api/v1/audit-trail",
        &no_permission,
        WEST,
        StatusCode::FORBIDDEN,
    )
    .await;
    get(
        &reader,
        "/api/v1/audit-trail",
        "invalid",
        HQ,
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let west = get(
        &reader,
        "/api/v1/audit-trail",
        &west_token,
        WEST,
        StatusCode::OK,
    )
    .await;
    assert!(west["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["resource_id"] == west_area["area_id"]));
    assert!(west["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["company_id"] == WEST.to_string()));
}
