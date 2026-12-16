use std::{
    env,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use osc_rest::{
    application::{
        rbac::RbacService,
        use_cases::mcp::{ConnectorSecrets, McpService, McpTransport},
        AuthService,
    },
    domain::entities::mcp::{AuthType, HealthStatus, McpError},
    infrastructure::{
        hris_client::HrisClientImpl,
        mcp_client::HttpMcp,
        postgres::PgAuthRepository,
        repositories::{mcp_repo::McpRepository, rbac_repo::RbacRepository},
        security::{mcp::McpCipher, Crypto},
    },
    presentation::router::mcp_router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::rbac_tests::{request, token};

const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const COMPANY_ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000002);
const ENDPOINT: &str = "https://diagnostics.example.test/mcp";
const TOOLS: &str = "/api/v1/gateway/mcp/tools";
const LOGS: &str = "/api/v1/gateway/mcp/logs";
const KEY: &str = "only-synthetic-fixture-value";

#[test]
fn mcp_approval_and_aes_envelope_are_tenant_bound() {
    let client = HttpMcp::new(vec![(WEST, ENDPOINT.into())]).unwrap();
    assert_eq!(
        client.approved_endpoint(WEST, ENDPOINT).as_deref(),
        Some(ENDPOINT)
    );
    assert!(client.approved_endpoint(HQ, ENDPOINT).is_none());
    assert!(client
        .approved_endpoint(WEST, "https://diagnostics.example.test/other")
        .is_none());
    assert!(client
        .approved_endpoint(WEST, "https://diagnostics.example.test/mcp?x=1")
        .is_none());
    assert!(HttpMcp::new(vec![(WEST, "https://localhost/mcp".into())]).is_err());

    let key = McpCipher::new(Some(&[4; 32])).unwrap();
    let id = Uuid::new_v4();
    let first = key.seal(WEST, id, KEY.as_bytes()).unwrap();
    let second = key.seal(WEST, id, KEY.as_bytes()).unwrap();
    assert_ne!(first, second);
    assert_eq!(&*key.open(WEST, id, &first).unwrap(), KEY.as_bytes());
    assert!(key.open(HQ, id, &first).is_err());
    assert!(key.open(WEST, Uuid::new_v4(), &first).is_err());
}

#[derive(Default)]
struct FixtureTransport {
    fail: AtomicBool,
    calls: AtomicUsize,
}

#[async_trait]
impl McpTransport for FixtureTransport {
    fn approved_endpoint(&self, company: Uuid, endpoint: &str) -> Option<String> {
        (company == WEST && endpoint == ENDPOINT).then(|| endpoint.to_owned())
    }

    async fn health(
        &self,
        company: Uuid,
        endpoint: &str,
        auth: AuthType,
        key: Option<&[u8]>,
    ) -> Result<HealthStatus, McpError> {
        assert_eq!(company, WEST);
        assert_eq!(endpoint, ENDPOINT);
        assert_eq!(auth.as_str(), "bearer");
        assert!(key == Some(KEY.as_bytes()));
        self.calls.fetch_add(1, Ordering::Relaxed);
        if self.fail.load(Ordering::Relaxed) {
            Err(McpError::Downstream)
        } else {
            Ok(HealthStatus::Ok)
        }
    }
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL fixture with migration 019"]
async fn mcp_postgres_http_registry_enforces_scope_quota_and_circuit() {
    let db = PgPool::connect(&env::var("MCP_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let runtime = PgPool::connect(&env::var("MCP_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let main = Arc::new(Crypto::new(&[4; 32], &[5; 32]).unwrap());
    let repo = Arc::new(PgAuthRepository(runtime.clone()));
    let auth = Arc::new(AuthService {
        users: repo.clone(),
        hris: Arc::new(HrisClientImpl::new(vec![])),
        audit: repo.clone(),
        sessions: repo,
        security: main.clone(),
    });
    let transport = Arc::new(FixtureTransport::default());
    let cipher = Arc::new(McpCipher::new(Some(&[9; 32])).unwrap());
    let app = mcp_router(
        auth,
        Arc::new(RbacService {
            store: Arc::new(RbacRepository(runtime.clone())),
            passwords: main.clone(),
        }),
        Arc::new(McpService {
            store: Arc::new(McpRepository(runtime.clone())),
            secrets: cipher.clone(),
            transport: transport.clone(),
        }),
    );
    let west = token(&db, &main, WEST, ADMIN).await;
    let hq = token(&db, &main, HQ, ADMIN).await;
    let local_admin = token(&db, &main, WEST, COMPANY_ADMIN).await;
    sqlx::query("UPDATE public.trx_role_permission p SET can_create = false, can_update = false
        FROM public.dat_role r, public.dat_sub_module s WHERE p.role_id = r.id AND p.sub_module_id = s.sub_module_id
          AND r.company_id = $1 AND r.code = 'ROLE_COMPANY_ADMIN' AND s.sub_code = 'GW01'").bind(WEST)
        .execute(&db).await.unwrap();

    let input = json!({"tool_name":"health_check","endpoint_url":ENDPOINT,"auth_type":"bearer","api_key":KEY,"rate_limit_per_min":1});
    request(
        &app,
        Method::POST,
        TOOLS,
        &local_admin,
        WEST,
        input.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::POST,
        TOOLS,
        &hq,
        HQ,
        input.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    let row = request(
        &app,
        Method::POST,
        TOOLS,
        &west,
        WEST,
        input,
        StatusCode::CREATED,
    )
    .await;
    assert!(row.get("api_key").is_none() && row.get("api_key_encrypted").is_none());
    let tool: Uuid = serde_json::from_value(row["tool_id"].clone()).unwrap();
    let sealed: Vec<u8> =
        sqlx::query_scalar("SELECT api_key_encrypted FROM dat_mcp_tools WHERE tool_id = $1")
            .bind(tool)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(!sealed
        .windows(KEY.len())
        .any(|candidate| candidate == KEY.as_bytes()));
    assert!(cipher.open(WEST, tool, &sealed).unwrap().as_slice() == KEY.as_bytes());

    let path = format!("{TOOLS}/{tool}");
    let invoke = format!("{path}/invoke");
    request(
        &app,
        Method::POST,
        &invoke,
        &west,
        HQ,
        json!({}),
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::POST,
        &invoke,
        &hq,
        HQ,
        json!({}),
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        &app,
        Method::POST,
        &invoke,
        &local_admin,
        WEST,
        json!({}),
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::POST,
        &invoke,
        &west,
        WEST,
        json!({"arguments":{"extra":true}}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert_eq!(transport.calls.load(Ordering::Relaxed), 0);
    let hq_tools = request(
        &app,
        Method::GET,
        TOOLS,
        &hq,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(hq_tools["total"], 0);
    let unscoped: i64 = sqlx::query_scalar("SELECT count(*) FROM public.dat_mcp_tools")
        .fetch_one(&runtime)
        .await
        .unwrap();
    assert_eq!(unscoped, 0);

    let reply = request(
        &app,
        Method::POST,
        &invoke,
        &west,
        WEST,
        json!({}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(reply["status"], "ok");
    request(
        &app,
        Method::POST,
        &invoke,
        &west,
        WEST,
        json!({}),
        StatusCode::TOO_MANY_REQUESTS,
    )
    .await;
    request(
        &app,
        Method::PUT,
        &path,
        &west,
        WEST,
        json!({"rate_limit_per_min":10}),
        StatusCode::OK,
    )
    .await;

    transport.fail.store(true, Ordering::Relaxed);
    for _ in 0..3 {
        request(
            &app,
            Method::POST,
            &invoke,
            &west,
            WEST,
            json!({}),
            StatusCode::BAD_GATEWAY,
        )
        .await;
    }
    request(
        &app,
        Method::POST,
        &invoke,
        &west,
        WEST,
        json!({}),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(transport.calls.load(Ordering::Relaxed), 4);
    let audit = request(
        &app,
        Method::GET,
        LOGS,
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(audit["total"], 4);
    let items = audit["items"].as_array().unwrap();
    assert!(items
        .iter()
        .all(|item| item["duration_ms"].as_i64().is_some()
            && item["request_payload"] == json!({"name":"health_check"})));
    let successful = items
        .iter()
        .find(|item| item["log_id"] == reply["log_id"])
        .unwrap();
    assert_eq!(successful["response_status"], 200);
    assert_eq!(successful["duration_ms"], reply["duration_ms"]);
    let hq_logs = request(
        &app,
        Method::GET,
        LOGS,
        &hq,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(hq_logs["total"], 0);
}
