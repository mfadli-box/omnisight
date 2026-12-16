use axum::{http::StatusCode, Router};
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
const NON_FINANCE: Uuid = Uuid::from_u128(0x90000000_0000_4000_8000_000000000002);
const COSTS: &str = "/api/v1/financial/costs";
const RENTALS: &str = "/api/v1/financial/digisign-rentals";
const EXPENSES: &str = "/api/v1/financial/expenses";
const SUMMARY: &str = "/api/v1/financial/summary";

fn app_for(pool: PgPool, crypto: Arc<Crypto>) -> Router {
    let db = Arc::new(PgAuthRepository(pool.clone()));
    financial_router(
        Arc::new(AuthService {
            users: db.clone(),
            hris: Arc::new(HrisClientImpl::new(Vec::new())),
            audit: db.clone(),
            sessions: db,
            security: crypto.clone(),
        }),
        Arc::new(RbacService {
            store: Arc::new(RbacRepository(pool.clone())),
            passwords: crypto,
        }),
        Arc::new(FinancialService(FinancialRepository(pool))),
    )
}

#[tokio::test]
async fn financial_routes_require_a_session() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/unused")
        .unwrap();
    let app = app_for(pool, Arc::new(Crypto::new(&[7; 32], &[5; 32]).unwrap()));
    for (method, path) in [
        (Method::GET, COSTS),
        (Method::POST, EXPENSES),
        (Method::GET, RENTALS),
        (Method::POST, RENTALS),
        (Method::GET, SUMMARY),
    ] {
        request(
            &app,
            method,
            path,
            "invalid",
            WEST,
            Value::Null,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "requires a freshly migrated disposable PostgreSQL database"]
async fn financial_postgres_preserves_money_and_isolates_tenants() {
    let admin = PgPool::connect(&env::var("FINANCIAL_TEST_ADMIN_URL").unwrap())
        .await
        .unwrap();
    let pool = PgPool::connect(&env::var("FINANCIAL_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let crypto = Arc::new(Crypto::new(&[7; 32], &[5; 32]).unwrap());
    let app = app_for(pool, crypto.clone());
    let west_token = token(&admin, &crypto, WEST, ADMIN).await;
    let hq_token = token(&admin, &crypto, HQ, ADMIN).await;
    let forbidden_token = token(&admin, &crypto, WEST, NON_FINANCE).await;

    let area = Uuid::new_v4();
    let hidden_area = Uuid::new_v4();
    let store = format!("F{}", area.simple().to_string()[..12].to_ascii_uppercase());
    let hidden_store = format!(
        "F{}",
        hidden_area.simple().to_string()[..12].to_ascii_uppercase()
    );
    for (area, store) in [(area, &store), (hidden_area, &hidden_store)] {
        sqlx::query("INSERT INTO public.dat_area (id, company_id, code, name) VALUES ($1,$2,$3,'FB01 fixture')")
            .bind(area).bind(WEST).bind(store).execute(&admin).await.unwrap();
        sqlx::query("INSERT INTO public.dat_store (store_code, company_id, area_id, store_name) VALUES ($1,$2,$3,'FB01 fixture')")
            .bind(store).bind(WEST).bind(area).execute(&admin).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO public.trx_user_area_access (user_id, company_id, area_id) VALUES ($1,$2,$3)",
    )
    .bind(ADMIN)
    .bind(WEST)
    .bind(area)
    .execute(&admin)
    .await
    .unwrap();

    let straight = Uuid::new_v4();
    let declining = Uuid::new_v4();
    let hidden = Uuid::new_v4();
    for (tenant, asset, store_id, cost, salvage, months, method) in [
        (
            WEST,
            straight,
            Some(&store),
            "1000.0001",
            "100.0001",
            3,
            "STRAIGHT_LINE",
        ),
        (
            WEST,
            declining,
            Some(&store),
            "1000",
            "100",
            10,
            "DECLINING_BALANCE",
        ),
        (
            WEST,
            hidden,
            Some(&hidden_store),
            "99999",
            "0",
            12,
            "STRAIGHT_LINE",
        ),
        (HQ, straight, None, "321", "0", 12, "STRAIGHT_LINE"),
    ] {
        sqlx::query(
            "INSERT INTO public.dat_asset_costs (company_id, asset_id, store_id, category, purchase_cost,
                salvage_value, purchase_date, depreciation_months, depreciation_method)
             VALUES ($1,$2,$3,'HARDWARE',$4::text::numeric,$5::text::numeric,DATE '2024-01-31',$6,$7)",
        )
        .bind(tenant).bind(asset).bind(store_id).bind(cost).bind(salvage).bind(months).bind(method)
        .execute(&admin).await.unwrap();
    }

    for (date, expected_straight, expected_declining) in [
        ("2024-01-30", Value::Null, Value::Null),
        ("2024-02-29", json!("700.0001"), json!("800.0000")),
        ("2024-03-30", json!("700.0001"), json!("800.0000")),
        ("2024-03-31", json!("400.0001"), json!("640.0000")),
        ("2025-01-31", json!("100.0001"), json!("100.0000")),
    ] {
        let page = request(
            &app,
            Method::GET,
            &format!("{COSTS}?as_of={date}"),
            &west_token,
            WEST,
            Value::Null,
            StatusCode::OK,
        )
        .await;
        assert_eq!(page["total"], 2);
        let find = |asset: Uuid| {
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["asset_id"] == json!(asset))
                .unwrap()["book_value"]
                .clone()
        };
        assert_eq!(find(straight), expected_straight);
        assert_eq!(find(declining), expected_declining);
    }
    let hq_costs = request(
        &app,
        Method::GET,
        &format!("{COSTS}?as_of=2024-01-31"),
        &hq_token,
        HQ,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(hq_costs["total"], 1);
    assert_eq!(hq_costs["items"][0]["book_value"], "321.0000");

    let expense = json!({"asset_id": straight, "expense_type": "SERVICE", "amount": "22.0013",
        "expense_date": "2024-02-10"});
    let created = request(
        &app,
        Method::POST,
        EXPENSES,
        &west_token,
        WEST,
        expense.clone(),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(created["amount"], "22.0013");
    assert_eq!(created["store_id"], store);
    let mut wrong_store = expense.clone();
    wrong_store["store_id"] = json!(hidden_store);
    request(
        &app,
        Method::POST,
        EXPENSES,
        &west_token,
        WEST,
        wrong_store,
        StatusCode::NOT_FOUND,
    )
    .await;
    let mut invalid_amount = expense;
    invalid_amount["amount"] = json!("1.00001");
    request(
        &app,
        Method::POST,
        EXPENSES,
        &west_token,
        WEST,
        invalid_amount,
        StatusCode::BAD_REQUEST,
    )
    .await;
    request(
        &app,
        Method::POST,
        EXPENSES,
        &west_token,
        WEST,
        json!({"store_id": store, "expense_type": "LICENSE", "amount": 5.1001, "currency": "USD",
               "expense_date": "2024-02-14"}),
        StatusCode::CREATED,
    )
    .await;

    request(&app, Method::POST, RENTALS, &west_token, WEST,
        json!({"store_id": store, "vendor_name": "FB01 Fixture", "monthly_fee": "2900.01",
            "contract_start": "2024-02-15", "contract_end": "2024-02-29", "billing_cycle": "QUARTERLY"}),
        StatusCode::CREATED).await;
    let rentals = request(
        &app,
        Method::GET,
        &format!("{RENTALS}?as_of=2024-02-01"),
        &west_token,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(rentals["items"][0]["next_billing_date"], "2024-02-15");
    assert_eq!(rentals["items"][0]["billing_cycle_fee"], "8700.03");
    request(
        &app,
        Method::GET,
        RENTALS,
        &forbidden_token,
        WEST,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;

    let range = format!("{SUMMARY}?from=2024-01-01&to=2024-02-29");
    let result = request(
        &app,
        Method::GET,
        &range,
        &west_token,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        result["totals"][0],
        json!({
            "currency": "IDR", "purchase_cost": "2000.0001", "operational_expenses": "22.0013",
            "recurring_fees": "1500.0052", "total_cost": "3522.0066"
        })
    );
    assert_eq!(result["totals"][1]["total_cost"], "5.1001");
    assert_eq!(result["monthly_projection"][1]["month"], "2024-02-01");
    assert!(result["by_area_category"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["area_id"] == json!(area)));

    let asset_summary = request(
        &app,
        Method::GET,
        &format!("{range}&asset_id={straight}"),
        &west_token,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(asset_summary["totals"][0]["total_cost"], "1022.0014");
    request(
        &app,
        Method::GET,
        &format!("{range}&store_id={store}"),
        &hq_token,
        HQ,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    request(
        &app,
        Method::GET,
        &format!("{range}&store_id={hidden_store}"),
        &west_token,
        WEST,
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;

    sqlx::query(
        "INSERT INTO public.dat_asset_costs (company_id, asset_id, purchase_cost, purchase_date, depreciation_months)
         VALUES ($1, $2, 99999999999999.9999, DATE '2023-01-01', 2)",
    )
    .bind(WEST)
    .bind(Uuid::new_v4())
    .execute(&admin)
    .await
    .unwrap();
    let boundary = request(
        &app,
        Method::GET,
        &format!("{COSTS}?from=2023-01-01&to=2023-01-01&as_of=2023-02-01"),
        &west_token,
        WEST,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(boundary["items"][0]["book_value"], "50000000000000.0000");
}
