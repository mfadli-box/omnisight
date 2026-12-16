use std::time::Instant;

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    Router,
};
use chrono::Utc;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

use crate::{
    config::DmsRustFsConfig,
    rbac_tests::{request, token},
    *,
};

const HQ: Uuid = Uuid::from_u128(0x11111111_1111_1111_1111_111111111111);
const WEST: Uuid = Uuid::from_u128(0x22222222_2222_2222_2222_222222222222);
const ADMIN: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000001);
const OTHER: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000002);
const ROOT: &str = "/api/v1/reports";

fn app_for(
    pool: PgPool,
    crypto: Arc<Crypto>,
    config: Option<DmsRustFsConfig>,
) -> (Router, Arc<ReportingService>) {
    let repo = Arc::new(PgAuthRepository(pool.clone()));
    let service = Arc::new(ReportingService::new(
        ReportingRepository(pool.clone()),
        config,
    ));
    let app = reporting_router(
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
async fn reporting_requires_session() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/unused")
        .unwrap();
    let (app, _) = app_for(
        pool,
        Arc::new(Crypto::new(&[7; 32], &[5; 32]).unwrap()),
        None,
    );
    for (method, path) in [
        (Method::GET, "templates".to_owned()),
        (Method::POST, "generate".to_owned()),
        (Method::GET, "jobs".to_owned()),
        (Method::GET, format!("jobs/{}", Uuid::nil())),
        (Method::GET, format!("jobs/{}/download", Uuid::nil())),
        (Method::GET, "summaries/daily".to_owned()),
        (Method::GET, "summaries/monthly".to_owned()),
    ] {
        request(
            &app,
            method,
            &format!("{ROOT}/{path}"),
            "invalid",
            HQ,
            Value::Null,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }
}

async fn seed(admin: &PgPool, day: chrono::NaiveDate) {
    let mut tx = admin.begin().await.unwrap();
    let start = day.and_hms_opt(0, 0, 0).unwrap().and_utc();
    for (company, host) in [(HQ, "report-fixture-hq"), (WEST, "report-fixture-west")] {
        sqlx::query(
            "INSERT INTO public.dat_server (company_id, hostname, ip_address, status, created_at)
            VALUES ($1, $2, '192.0.2.1', 'ONLINE', $3)",
        )
        .bind(company)
        .bind(host)
        .bind(start)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    let monitor: Uuid = sqlx::query_scalar(
        "INSERT INTO public.dat_monitors
        (company_id, name, type, target_url, interval_sec, timeout_sec)
        VALUES ($1, 'RP01 monitor', 'http', 'http://fixture.invalid', 60, 5) RETURNING monitor_id",
    )
    .bind(HQ)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO public.trx_monitor_daily VALUES ($1, $2, $3, 4, 3, 25)")
        .bind(HQ)
        .bind(monitor)
        .bind(day)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO public.log_security_events
        (event_id, company_id, source_ip, attack_pattern, severity, raw_log, detected_at)
        VALUES (gen_random_uuid(), $1, '192.0.2.2', 'http_error_burst', 'medium', 'fixture', $2)",
    )
    .bind(HQ)
    .bind(start)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("SELECT public.create_monthly_audit_partition($1)")
        .bind(day)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO public.log_audit_trail (company_id, action_type, module_code, resource_id, new_state, created_at)
        VALUES ($1, 'UPDATE', 'RP01-FIXTURE', 'hidden-resource', '{\"hidden\":true}', $2)")
        .bind(HQ).bind(start).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO public.trx_tickets
        (company_id, title, description, category, priority, status, reporter_user_id,
         created_at, response_due_at, resolution_due_at, resolved_at)
        SELECT $1, 'fixture', 'fixture', 'NETWORK', 'HIGH', 'RESOLVED', $2,
            $3, $3 + interval '1 hour', $3 + interval '4 hours', $3 + elapsed
        FROM (VALUES (interval '2 hours'), (interval '5 hours')) AS t(elapsed)",
    )
    .bind(HQ)
    .bind(ADMIN)
    .bind(start)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO public.dat_asset_costs
        (company_id, asset_id, purchase_cost, depreciation_months, purchase_date, currency)
        VALUES ($1, gen_random_uuid(), 1000, 12, ($2::date - interval '3 months')::date, 'IDR'),
               ($1, gen_random_uuid(), 9000, 12, ($2::date - interval '3 months')::date, 'USD')",
    )
    .bind(HQ)
    .bind(day)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO public.dat_store (store_code, company_id, area_id, store_name)
         SELECT 'RP01STORE', company_id, id, 'RP01 fixture' FROM public.dat_area
         WHERE company_id = $1 ORDER BY id LIMIT 1",
    )
    .bind(HQ)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO public.trx_digisign_rentals
            (company_id, store_id, vendor_name, monthly_fee, contract_start, contract_end, billing_cycle)
         SELECT $1, 'RP01STORE', 'Fixture', 100 * ((month_start + interval '1 month')::date - month_start),
                $2::date, $2::date, 'MONTHLY'
         FROM (SELECT date_trunc('month', $2::date::timestamp)::date AS month_start) AS bounds",
    )
    .bind(HQ)
    .bind(day)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("CALL public.aggregate_daily_summary($1)")
        .bind(day)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("CALL public.aggregate_daily_summary($1)")
        .bind(day)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL and RustFS with reports bucket"]
async fn reporting_postgres_and_rustfs_generate_and_stream() {
    let admin = PgPool::connect(&env::var("REPORTING_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let pool = PgPool::connect(&env::var("REPORTING_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let crypto = Arc::new(Crypto::new(&[7; 32], &[5; 32]).unwrap());
    let config = DmsRustFsConfig {
        endpoint: env::var("REPORTING_TEST_RUSTFS_ENDPOINT").unwrap(),
        region: "us-east-1".into(),
        access_key: env::var("REPORTING_TEST_RUSTFS_ACCESS_KEY").unwrap().into(),
        secret_key: env::var("REPORTING_TEST_RUSTFS_SECRET_KEY").unwrap().into(),
    };
    let (app, service) = app_for(pool.clone(), crypto.clone(), Some(config));
    let (audit, audit_worker) = AuditQueue::start(Arc::new(AuditRepository(pool)), Vec::new());
    let app = audit.layer(app);
    let hq = token(&admin, &crypto, HQ, ADMIN).await;
    let west = token(&admin, &crypto, WEST, ADMIN).await;
    let other = token(&admin, &crypto, WEST, OTHER).await;
    let day = Utc::now().date_naive().pred_opt().unwrap();
    seed(&admin, day).await;

    let templates_path = format!("{ROOT}/templates");
    let generate_path = format!("{ROOT}/generate");
    let template_rows = request(
        &app,
        Method::GET,
        &templates_path,
        &hq,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let templates = template_rows.as_array().unwrap();
    assert_eq!(templates.len(), 5);
    request(
        &app,
        Method::GET,
        &templates_path,
        &other,
        WEST,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    let range = format!("from={day}&to={day}");
    let daily = request(
        &app,
        Method::GET,
        &format!("{ROOT}/summaries/daily?{range}"),
        &hq,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(daily.as_array().unwrap().len(), 1);
    assert_eq!(daily[0]["total_assets"], 1);
    assert_eq!(daily[0]["active_monitors"], 1);
    assert_eq!(daily[0]["uptime_percentage"], 75.0);
    assert_eq!(daily[0]["total_tickets_opened"], 2);
    assert_eq!(daily[0]["total_tickets_resolved"], 2);
    assert_eq!(daily[0]["total_security_events"], 1);
    let monthly = request(
        &app,
        Method::GET,
        &format!("{ROOT}/summaries/monthly?{range}"),
        &hq,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(monthly[0]["sla_compliance_rate"], 50.0);
    assert_eq!(monthly[0]["total_depreciated_cost"], "250.0000");
    assert_eq!(monthly[0]["digisign_rental_cost"], "100.0000");

    let foreign = json!({"template_id": templates[0]["template_id"], "from":day, "to":day});
    request(
        &app,
        Method::POST,
        &generate_path,
        &west,
        WEST,
        foreign,
        StatusCode::NOT_FOUND,
    )
    .await;
    let mut jobs = Vec::new();
    for template in templates {
        let queued = request(
            &app,
            Method::POST,
            &generate_path,
            &hq,
            HQ,
            json!({"template_id":template["template_id"],"from":day,"to":day}),
            StatusCode::ACCEPTED,
        )
        .await;
        assert_eq!(queued["status"], "QUEUED");
        assert!(queued.get("file_path").is_none());
        jobs.push((queued["job_id"].as_str().unwrap().to_owned(), template));
    }

    let start = Instant::now();
    let mut timings = Vec::new();
    for _ in 0..30 {
        let started = Instant::now();
        request(
            &app,
            Method::POST,
            &generate_path,
            &hq,
            HQ,
            json!({"template_id":templates[0]["template_id"],"from":day,"to":day}),
            StatusCode::ACCEPTED,
        )
        .await;
        timings.push(started.elapsed().as_micros());
    }
    timings.sort();
    println!(
        "RP01 enqueue warm Axum p50={}us p95={}us max={}us total={}us",
        timings[14],
        timings[28],
        timings[29],
        start.elapsed().as_micros()
    );

    let first_job = format!("{ROOT}/jobs/{}", jobs[0].0);
    request(
        &app,
        Method::GET,
        &first_job,
        &west,
        WEST,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        &app,
        Method::GET,
        &format!("{first_job}/download"),
        &hq,
        HQ,
        Value::Null,
        StatusCode::CONFLICT,
    )
    .await;
    let expired_id: Uuid = jobs[0].0.parse().unwrap();
    sqlx::query(
        "UPDATE public.trx_report_jobs SET status = 'RUNNING', lease_id = gen_random_uuid(),
            lease_until = now() - interval '1 second', attempts = 1 WHERE job_id = $1",
    )
    .bind(expired_id)
    .execute(&admin)
    .await
    .unwrap();
    let worker = tokio::spawn(async move { service.run().await });
    for (id, template) in jobs {
        let job_path = format!("{ROOT}/jobs/{id}");
        let done = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let job = request(
                    &app,
                    Method::GET,
                    &job_path,
                    &hq,
                    HQ,
                    Value::Null,
                    StatusCode::OK,
                )
                .await;
                match job["status"].as_str().unwrap() {
                    "COMPLETED" => break job,
                    "FAILED" => panic!("report failed: {job}"),
                    _ => tokio::time::sleep(Duration::from_millis(250)).await,
                }
            }
        })
        .await
        .unwrap();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("{job_path}/download"))
                    .header(header::AUTHORIZATION, format!("Bearer {hq}"))
                    .header("x-company-id", HQ.to_string())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let xlsx = template["format_type"] == "XLSX";
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            if xlsx {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            } else {
                "application/pdf"
            }
        );
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            bytes.len() as u64,
            done["file_size_bytes"].as_u64().unwrap()
        );
        if xlsx {
            assert!(bytes.starts_with(b"PK\x03\x04"));
        } else {
            assert!(bytes.starts_with(b"%PDF-") && bytes.ends_with(b"%%EOF"));
            assert!(!bytes
                .windows(b"hidden-resource".len())
                .any(|bytes| bytes == b"hidden-resource"));
        }
        if let Ok(directory) = env::var("REPORTING_TEST_OUTPUT_DIR") {
            let name = template["code"].as_str().unwrap();
            let extension = if xlsx { "xlsx" } else { "pdf" };
            std::fs::write(
                std::path::Path::new(&directory).join(format!("{name}.{extension}")),
                bytes,
            )
            .unwrap();
        }
    }
    let attempts: i32 =
        sqlx::query_scalar("SELECT attempts FROM public.trx_report_jobs WHERE job_id = $1")
            .bind(expired_id)
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(attempts, 2);
    worker.abort();
    drop(app);
    audit_worker.await.unwrap();
}
