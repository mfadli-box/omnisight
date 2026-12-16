use axum::{http::StatusCode, Router};
use chrono::{DateTime, Duration as ChronoDuration, FixedOffset, Utc};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use uuid::Uuid;

use crate::{
    rbac_tests::{request, token},
    *,
};

const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const REPORTER: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000002);
const TICKETS: &str = "/api/v1/tickets";

fn app_for(pool: PgPool, crypto: Arc<Crypto>) -> (Router, Arc<TicketingService>) {
    let repo = Arc::new(PgAuthRepository(pool.clone()));
    let service = Arc::new(TicketingService(TicketingRepository(pool.clone())));
    let app = ticketing_router(
        Arc::new(AuthService {
            users: repo.clone(),
            hris: Arc::new(HrisClientImpl::new(Vec::new())),
            audit: repo.clone(),
            sessions: repo,
            security: crypto.clone(),
        }),
        Arc::new(RbacService {
            store: Arc::new(RbacRepository(pool)),
            passwords: crypto,
        }),
        service.clone(),
    );
    (app, service)
}

#[tokio::test]
async fn ticketing_routes_require_a_session() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/unused")
        .unwrap();
    let (app, _) = app_for(pool, Arc::new(Crypto::new(&[7; 32], &[5; 32]).unwrap()));
    for (method, path) in [
        (Method::GET, TICKETS.to_owned()),
        (Method::POST, TICKETS.to_owned()),
        (Method::PUT, format!("{TICKETS}/{}/status", Uuid::nil())),
        (Method::POST, format!("{TICKETS}/{}/comments", Uuid::nil())),
    ] {
        request(
            &app,
            method,
            &path,
            "invalid",
            WEST,
            Value::Null,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }
}

fn ticket_input(priority: &str, store: Option<&str>) -> Value {
    json!({
        "title": "Port toko terputus",
        "description": "Periksa koneksi.\nLaporkan hasil penanganan.",
        "category": "NETWORK", "priority": priority, "store_id": store
    })
}

fn timestamp(ticket: &Value, field: &str) -> DateTime<Utc> {
    ticket[field].as_str().unwrap().parse().unwrap()
}

async fn expire_ticket(admin: &PgPool, ticket_id: &Value) {
    sqlx::query(
        "UPDATE public.trx_tickets SET created_at = now() - interval '3 hours',
             response_due_at = now() - interval '2 hours', resolution_due_at = now() - interval '1 hour'
         WHERE ticket_id = $1",
    )
    .bind(ticket_id.as_str().unwrap().parse::<Uuid>().unwrap())
    .execute(admin)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires a freshly migrated disposable PostgreSQL database"]
async fn ticketing_postgres_handles_tenant_lifecycle_and_sla() {
    let admin = PgPool::connect(&env::var("TICKETING_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let pool = PgPool::connect(&env::var("TICKETING_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let crypto = Arc::new(Crypto::new(&[7; 32], &[5; 32]).unwrap());
    let (app, service) = app_for(pool, crypto.clone());
    let west = token(&admin, &crypto, WEST, ADMIN).await;
    let hq = token(&admin, &crypto, HQ, ADMIN).await;
    let reporter = token(&admin, &crypto, WEST, REPORTER).await;

    let area = Uuid::new_v4();
    let store = format!("T{}", area.simple().to_string()[..12].to_ascii_uppercase());
    sqlx::query("INSERT INTO public.dat_area (id, company_id, code, name) VALUES ($1, $2, $3, 'TC01 fixture')")
        .bind(area).bind(WEST).bind(&store).execute(&admin).await.unwrap();
    sqlx::query("INSERT INTO public.dat_store (store_code, company_id, area_id, store_name) VALUES ($1, $2, $3, 'TC01 fixture')")
        .bind(&store).bind(WEST).bind(area).execute(&admin).await.unwrap();
    sqlx::query("INSERT INTO public.trx_user_area_access (user_id, company_id, area_id) VALUES ($1, $2, $3)")
        .bind(ADMIN).bind(WEST).bind(area).execute(&admin).await.unwrap();
    sqlx::query(
        "UPDATE public.trx_role_permission SET can_view = true, can_create = true, can_update = false
         WHERE role_id = (SELECT id FROM public.dat_role WHERE company_id = $1 AND code = 'ROLE_COMPANY_ADMIN')
           AND sub_module_id = (SELECT sub_module_id FROM public.dat_sub_module WHERE sub_code = 'TC01')",
    )
    .bind(WEST).execute(&admin).await.unwrap();
    sqlx::query(
        "INSERT INTO public.dat_sla_policies (company_id, priority, target_response_mins, target_resolution_mins, is_active)
         VALUES ($1, 'HIGH', 7, 31, true), ($1, 'LOW', 1, 2, false), ($2, 'CRITICAL', 3, 9, true)",
    )
    .bind(WEST).bind(HQ).execute(&admin).await.unwrap();

    for (session, company) in [(&hq, HQ), (&reporter, WEST)] {
        request(
            &app,
            Method::POST,
            TICKETS,
            session,
            company,
            ticket_input("HIGH", Some(&store)),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    let (high, low, medium, critical, hq_critical) = tokio::join!(
        request(
            &app,
            Method::POST,
            TICKETS,
            &west,
            WEST,
            ticket_input("HIGH", Some(&store)),
            StatusCode::CREATED
        ),
        request(
            &app,
            Method::POST,
            TICKETS,
            &reporter,
            WEST,
            ticket_input("LOW", None),
            StatusCode::CREATED
        ),
        request(
            &app,
            Method::POST,
            TICKETS,
            &west,
            WEST,
            ticket_input("MEDIUM", None),
            StatusCode::CREATED
        ),
        request(
            &app,
            Method::POST,
            TICKETS,
            &west,
            WEST,
            ticket_input("CRITICAL", None),
            StatusCode::CREATED
        ),
        request(
            &app,
            Method::POST,
            TICKETS,
            &hq,
            HQ,
            ticket_input("CRITICAL", None),
            StatusCode::CREATED
        ),
    );
    let mut sequences = Vec::new();
    for (ticket, response, resolution) in [
        (&high, 7, 31),
        (&low, 480, 2880),
        (&medium, 240, 1440),
        (&critical, 15, 120),
        (&hq_critical, 3, 9),
    ] {
        let created = timestamp(ticket, "created_at");
        assert_eq!(
            timestamp(ticket, "response_due_at") - created,
            ChronoDuration::minutes(response)
        );
        assert_eq!(
            timestamp(ticket, "resolution_due_at") - created,
            ChronoDuration::minutes(resolution)
        );
        let local = created.with_timezone(&FixedOffset::east_opt(7 * 3600).unwrap());
        let prefix = format!("TCK-{}-", local.format("%Y%m"));
        let number = ticket["ticket_number"]
            .as_str()
            .unwrap()
            .strip_prefix(&prefix)
            .unwrap();
        assert!(number.len() >= 4);
        sequences.push((prefix, number.parse::<i64>().unwrap()));
    }
    sequences.sort();
    for pair in sequences.windows(2) {
        if pair[0].0 == pair[1].0 {
            assert_eq!(pair[1].1, pair[0].1 + 1);
        }
    }
    assert_eq!(low["reporter_user_id"], json!(REPORTER));

    let high_id = high["ticket_id"].as_str().unwrap();
    let status = format!("{TICKETS}/{high_id}/status");
    let comments = format!("{TICKETS}/{high_id}/comments");
    for (session, company) in [(&hq, HQ), (&reporter, WEST)] {
        request(
            &app,
            Method::POST,
            &comments,
            session,
            company,
            json!({"comment_text":"halo"}),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    request(
        &app,
        Method::PUT,
        &status,
        &hq,
        HQ,
        json!({"status":"IN_PROGRESS"}),
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        &app,
        Method::PUT,
        &status,
        &reporter,
        WEST,
        json!({"status":"IN_PROGRESS"}),
        StatusCode::FORBIDDEN,
    )
    .await;
    request(
        &app,
        Method::PUT,
        &status,
        &west,
        WEST,
        json!({"status":"RESOLVED"}),
        StatusCode::CONFLICT,
    )
    .await;
    request(
        &app,
        Method::PUT,
        &status,
        &west,
        WEST,
        json!({"status":"IN_PROGRESS", "assignee_user_id":REPORTER}),
        StatusCode::NOT_FOUND,
    )
    .await;
    let started = request(
        &app,
        Method::PUT,
        &status,
        &west,
        WEST,
        json!({"status":"IN_PROGRESS", "assignee_user_id":ADMIN}),
        StatusCode::OK,
    )
    .await;
    assert!(timestamp(&started, "first_response_at") >= timestamp(&high, "created_at"));

    let page = request(&app, Method::GET,
        &format!("{TICKETS}?status=IN_PROGRESS&priority=HIGH&category=NETWORK&assignee_user_id={ADMIN}&store_id={store}&page_size=1"),
        &west, WEST, Value::Null, StatusCode::OK).await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["ticket_id"], high["ticket_id"]);
    let page = request(
        &app,
        Method::GET,
        &format!("{TICKETS}?page=2&page_size=1"),
        &reporter,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["items"].as_array().unwrap().len(), 1);

    let low_id = low["ticket_id"].as_str().unwrap();
    let low_comments = format!("{TICKETS}/{low_id}/comments");
    request(
        &app,
        Method::POST,
        &low_comments,
        &reporter,
        WEST,
        json!({"comment_text":"catatan internal", "is_internal":true}),
        StatusCode::FORBIDDEN,
    )
    .await;
    let comment = request(
        &app,
        Method::POST,
        &low_comments,
        &reporter,
        WEST,
        json!({"comment_text":"  pembaruan  "}),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(comment["comment_text"], "pembaruan");
    assert_eq!(comment["author_user_id"], json!(REPORTER));
    let internal = request(
        &app,
        Method::POST,
        &comments,
        &west,
        WEST,
        json!({"comment_text":"catatan teknisi", "is_internal":true}),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(internal["is_internal"], true);

    let medium_status = format!("{TICKETS}/{}/status", medium["ticket_id"].as_str().unwrap());
    request(
        &app,
        Method::PUT,
        &medium_status,
        &west,
        WEST,
        json!({"status":"IN_PROGRESS"}),
        StatusCode::OK,
    )
    .await;
    let on_time = request(
        &app,
        Method::PUT,
        &medium_status,
        &west,
        WEST,
        json!({"status":"RESOLVED"}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(on_time["is_sla_breached"], false);

    expire_ticket(&admin, &high["ticket_id"]).await;
    let resolved = request(
        &app,
        Method::PUT,
        &status,
        &west,
        WEST,
        json!({"status":"RESOLVED"}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(resolved["is_sla_breached"], true);
    assert_eq!(resolved["assignee_user_id"], json!(ADMIN));
    let closed = request(
        &app,
        Method::PUT,
        &status,
        &west,
        WEST,
        json!({"status":"CLOSED", "assignee_user_id":null}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(closed["resolved_at"], resolved["resolved_at"]);
    assert_eq!(closed["assignee_user_id"], Value::Null);
    request(
        &app,
        Method::PUT,
        &status,
        &west,
        WEST,
        json!({"status":"CLOSED"}),
        StatusCode::OK,
    )
    .await;
    let history: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM public.log_ticket_history WHERE ticket_id = $1 ORDER BY created_at, history_id",
    ).bind(high_id.parse::<Uuid>().unwrap()).fetch_all(&admin).await.unwrap();
    assert_eq!(history, ["OPEN", "IN_PROGRESS", "RESOLVED", "CLOSED"]);

    expire_ticket(&admin, &low["ticket_id"]).await;
    let worker = tokio::spawn(async move { service.run_sla_worker().await });
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let page = request(
                &app,
                Method::GET,
                &format!("{TICKETS}?priority=LOW"),
                &reporter,
                WEST,
                Value::Null,
                StatusCode::OK,
            )
            .await;
            if page["items"][0]["is_sla_breached"] == true {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    worker.abort();

    let page = request(
        &app,
        Method::GET,
        &format!("{TICKETS}?priority=CRITICAL"),
        &west,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["ticket_id"], critical["ticket_id"]);
    assert_eq!(page["items"][0]["is_sla_breached"], false);
}
