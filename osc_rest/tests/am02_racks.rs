use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use jsonwebtoken::{encode, EncodingKey, Header};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

#[tokio::test]
#[ignore = "Memerlukan basis data uji sementara dengan seed dan grant AM02"]
async fn rack_placement_flow() {
    let db = PgPool::connect(&std::env::var("AM02_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let mut secret = [0; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut secret).unwrap();
    let app = osc_rest::api::dcim::router(db.clone(), &STANDARD.encode(secret)).unwrap();
    let token = {
        encode(&Header::default(), &json!({
        "user_id":"40000000-0000-0000-0000-000000000001","company_id":"00000000-0000-0000-0000-000000000001",
        "role_id":"30000000-0000-0000-0000-000000000001","exp":4102444800_i64,
        "permissions":{"AM02":{"can_read":true,"can_create":true,"can_update":true,"can_delete":true,"can_execute":false}}
    }),&EncodingKey::from_secret(&secret)).unwrap()
    };
    let call = |method: &str, path: String, body: Value| {
        let app = app.clone();
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        async move {
            let response = app.oneshot(request).await.unwrap();
            let status = response.status().as_u16();
            let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            (
                status,
                serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
            )
        }
    };
    let check = |method: &str, path: String, body: Value, expected: u16| {
        let response = call(method, path, body);
        async move {
            let (status, body) = response.await;
            assert_eq!(status, expected);
            body
        }
    };
    let rack: Uuid = sqlx::query_scalar(
        "WITH dc AS (
        INSERT INTO dat_datacenter(company_id,dc_code,dc_name) VALUES
        ('00000000-0000-0000-0000-000000000001','AM02','Test') RETURNING datacenter_id)
        INSERT INTO dat_rack_frame(datacenter_id,rack_code,rack_name,max_power_watts)
        SELECT datacenter_id,'TEST','Test',400 FROM dc RETURNING rack_id",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let assets: Vec<Uuid> = sqlx::query_scalar("WITH c AS (
        INSERT INTO dat_asset_category(category_name,useful_life_years,salvage_percent)
        VALUES ('Test',1,0) RETURNING category_id)
        INSERT INTO dat_asset(company_id,category_id,asset_tag,serial_number,asset_name,purchase_date,purchase_cost)
        SELECT '00000000-0000-0000-0000-000000000001',category_id,'AM02-'||i,'serial','server',CURRENT_DATE,0
        FROM c CROSS JOIN generate_series(1,2) i RETURNING asset_id")
        .fetch_all(&db).await.unwrap();
    let path = format!("/api/v1/am/racks/{rack}");
    let placements = format!("{path}/placements");
    let p = json!({"start_u_position":41,"u_height":2,"power_draw_watts":420,"weight_kg":12.125});
    let mut body = p.clone();
    body["asset_id"] = json!(assets[0]);
    check("POST", placements.clone(), body.clone(), 201).await;
    body["asset_id"] = json!(assets[1]);
    body["start_u_position"] = json!(42);
    check("POST", placements.clone(), body.clone(), 422).await;
    body["u_height"] = json!(1);
    check("POST", placements.clone(), body.clone(), 409).await;
    let map = check("GET", path.clone(), Value::Null, 200).await;
    assert_eq!(map["slots"].as_array().unwrap().len(), 42);
    assert_eq!(map["slots"][0]["placement"]["asset_id"], json!(assets[0]));
    assert_eq!(map["slots"][1]["placement"]["asset_id"], json!(assets[0]));
    assert!(map["slots"][2]["placement"].is_null());
    assert_eq!(map["total_power_watts"], 420);
    assert_eq!(map["total_weight_kg"], 12.125);
    assert_eq!(map["power_over_capacity"], true);
    let mut moved = p;
    moved["start_u_position"] = json!(1);
    check("PUT", format!("{placements}/{}", assets[0]), moved, 204).await;
    check("POST", placements.clone(), body, 201).await;
    for asset in &assets {
        check("DELETE", format!("{placements}/{asset}"), Value::Null, 204).await;
    }
    let map = check("GET", path, Value::Null, 200).await;
    assert_eq!(map["total_power_watts"], 0);

    let place = |id| {
        call(
            "POST",
            placements.clone(),
            json!({
                "asset_id":id,"start_u_position":2,"u_height":1,"power_draw_watts":90,"weight_kg":1
            }),
        )
    };
    let (left, right) = tokio::join!(place(assets[0]), place(assets[1]));
    let mut statuses = [left.0, right.0];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409]);
}
