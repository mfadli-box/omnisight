use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use jsonwebtoken::{encode, EncodingKey, Header};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

#[tokio::test]
#[ignore = "Memerlukan basis data uji sementara dengan seed dan grant AM03"]
async fn store_equipment_flow() {
    let db = PgPool::connect(&std::env::var("AM03_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let mut secret = [0; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut secret).unwrap();
    let app = osc_rest::api::store_cmdb::router(db.clone(), &STANDARD.encode(secret)).unwrap();
    let token = {
        encode(&Header::default(), &json!({
        "user_id":"40000000-0000-0000-0000-000000000001","company_id":"00000000-0000-0000-0000-000000000001",
        "role_id":"30000000-0000-0000-0000-000000000001","exp":4102444800_i64,
        "permissions":{"AM03":{"can_read":true,"can_create":true,"can_update":true,"can_delete":true,"can_execute":false}}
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
    let store = "20000000-0000-0000-0000-000000000001";
    for slot in ["Kasir-01", "Self-Service-01"] {
        sqlx::query("INSERT INTO dat_store_pos(store_id,pos_slot,pc_model,ram_capacity,printer_model) VALUES ($1::uuid,$2,'PC','8GB','USB')")
            .bind(store).bind(slot).execute(&db).await.unwrap();
    }
    let path = format!("/api/v1/am/stores/{store}/equipment");
    let mut edc = json!({"bank_name":"BCA","edc_model":"X","connection_type":"LAN","connect_target":"Kasir-01","mid_code":"0007","tid_code":"0012"});
    let edc_id = check("POST", format!("{path}/edc"), edc.clone(), 201).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let item = format!("{path}/edc/{edc_id}");
    let list = "/api/v1/am/store-assets";
    for q in ["tid=0012", "mid=0007", "tid=0012&mid=0007"] {
        let rows = check("GET", format!("{list}?{q}"), Value::Null, 200).await;
        assert_eq!(rows.as_array().unwrap().len(), 1);
        assert_eq!(
            rows[0]["company"]["id"],
            "00000000-0000-0000-0000-000000000001"
        );
        assert_eq!(
            rows[0]["area"]["id"],
            "10000000-0000-0000-0000-000000000001"
        );
        assert_eq!(rows[0]["store"]["id"], store);
        assert_eq!(rows[0]["edc"][0]["id"], edc_id);
        assert!(rows[0]["edc"][0]["pos_id"].is_string());
    }
    for (bank, link) in [("Mandiri", "H2H"), ("BRI", "Dial-up")] {
        edc["bank_name"] = json!(bank);
        edc["connection_type"] = json!(link);
        edc["connect_target"] = json!("Self-Service-01");
        check("PUT", item.clone(), edc.clone(), 204).await;
    }
    edc["connect_target"] = json!("absent");
    check("PUT", item.clone(), edc.clone(), 404).await;
    edc["connection_type"] = json!("invalid");
    check("PUT", item.clone(), edc, 422).await;
    let mut signage = json!({"pc_brand":"BMax","pc_serial_number":"B-1","rental_status":"YA","displays":[{"brand":"Aqua","serial_number":"A-1"},{"brand":"Aqua","serial_number":"A-2"}]});
    let id = check("POST", format!("{path}/digisign"), signage.clone(), 201).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let sign_item = format!("{path}/digisign/{id}");
    let rows = check("GET", format!("{list}?store_id={store}"), Value::Null, 200).await;
    assert_eq!(rows[0]["digisign"][0]["tv2_serial_number"], "A-2");
    assert_eq!(rows[0]["edc"][0]["connection_type"], "Dial-up");
    signage["displays"].as_array_mut().unwrap().pop();
    check("PUT", sign_item.clone(), signage, 204).await;
    let rows = check("GET", format!("{list}?mid=0007"), Value::Null, 200).await;
    assert_eq!(rows[0]["digisign"][0]["tv_unit_count"], 1);
    assert!(rows[0]["digisign"][0]["tv2_serial_number"].is_null());
    check(
        "GET",
        format!("{list}?area_id=10000000-0000-0000-0000-000000000002"),
        Value::Null,
        403,
    )
    .await;
    check("DELETE", item, Value::Null, 204).await;
    check("DELETE", sign_item, Value::Null, 204).await;
    assert_eq!(
        check("GET", format!("{list}?tid=0012"), Value::Null, 200).await,
        json!([])
    );
}
