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
#[ignore = "Memerlukan basis data uji sementara dengan seed dan grant AM01"]
async fn store_inventory_and_vault() {
    let db = PgPool::connect(&std::env::var("AM01_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let mut secret = [0; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut secret).unwrap();
    let app = osc_rest::api::assets::router(
        db.clone(),
        &STANDARD.encode(secret),
        Some(&STANDARD.encode(secret)),
    )
    .unwrap();
    let token = |execute| {
        encode(&Header::default(), &json!({
        "user_id":"40000000-0000-0000-0000-000000000001","company_id":"00000000-0000-0000-0000-000000000001",
        "role_id":"30000000-0000-0000-0000-000000000001","exp":4102444800_i64,
        "permissions":{"AM01":{"can_read":true,"can_create":true,"can_update":true,"can_delete":true,"can_execute":execute}}
    }),&EncodingKey::from_secret(&secret)).unwrap()
    };
    let call = |method: &str, path: String, body: Value, expected: u16, execute: bool| {
        let app = app.clone();
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {}", token(execute)))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        async move {
            let response = app.oneshot(request).await.unwrap();
            assert_eq!(response.status().as_u16(), expected);
            let headers = response.headers().clone();
            let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            (
                headers,
                serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
            )
        }
    };
    let store = "/api/v1/am/stores/20000000-0000-0000-0000-000000000001";
    let (_, stores) = call(
        "GET",
        "/api/v1/am/stores?area_id=10000000-0000-0000-0000-000000000001".into(),
        Value::Null,
        200,
        true,
    )
    .await;
    assert_eq!(
        stores,
        json!([{
            "id":"20000000-0000-0000-0000-000000000001",
            "label":"OmniSight Tower HQ","sublabel":"ST-HQ-TWR"
        }])
    );
    call(
        "GET",
        "/api/v1/am/stores?area_id=10000000-0000-0000-0000-000000000002".into(),
        Value::Null,
        403,
        true,
    )
    .await;
    let hardware = format!("{store}/hardware");
    let asset_id = Uuid::new_v4();
    sqlx::query("WITH category AS (
        INSERT INTO dat_asset_category(category_name,useful_life_years,salvage_percent)
        VALUES ($1::uuid::text,1,10) RETURNING category_id
    ), asset AS (
        INSERT INTO dat_asset(asset_id,company_id,category_id,asset_tag,serial_number,asset_name,purchase_date,purchase_cost)
        SELECT $1,'00000000-0000-0000-0000-000000000001',category_id,$1::uuid::text,'unit','POS',CURRENT_DATE-731,1500.50 FROM category
        RETURNING asset_id
    ) INSERT INTO trx_asset_assignment(asset_id,assigned_to_store)
      SELECT asset_id,'20000000-0000-0000-0000-000000000001' FROM asset")
        .bind(asset_id).execute(&db).await.unwrap();
    let (_, inventory) = call("GET", hardware.clone(), Value::Null, 200, true).await;
    assert!(inventory["assets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["asset_id"] == asset_id.to_string() && a["book_value"] == 150.05));
    for mut item in [
        json!({"kind":"pos","pos_slot":"AM01","pc_model":"PC","ram_capacity":"16 GB","printer_model":"Printer"}),
        json!({"kind":"telephony","phone_type":"Mobile","phone_number":"123","ip_address":"192.0.2.1"}),
    ] {
        let (_, created) = call("POST", hardware.clone(), item.clone(), 201, true).await;
        let kind = item["kind"].as_str().unwrap().to_owned();
        let path = format!("{hardware}/{kind}/{}", created["id"].as_str().unwrap());
        item["is_active"] = json!(false);
        call("PUT", path.clone(), item, 204, true).await;
        let (_, listed) = call("GET", hardware.clone(), Value::Null, 200, true).await;
        assert!(listed[&kind]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == created["id"] && r["is_active"] == false));
        call("DELETE", path.clone(), Value::Null, 204, true).await;
        call("DELETE", path, Value::Null, 404, true).await;
    }
    let accounts = format!("{store}/accounts");
    let password = Uuid::new_v4().to_string();
    let (_, created) = call(
        "POST",
        accounts.clone(),
        json!({"account_type":"GoBiz","username":"merchant","password":password}),
        201,
        true,
    )
    .await;
    let id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    let ciphertext: String =
        sqlx::query_scalar("SELECT encrypted_password FROM dat_store_account WHERE id=$1")
            .bind(id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(ciphertext.starts_with("v1:") && !ciphertext.contains(&password));
    let (_, listed) = call("GET", accounts.clone(), Value::Null, 200, false).await;
    assert!(listed
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r.get("password").is_none() && r.get("encrypted_password").is_none()));
    let reveal = format!("{accounts}/{id}/reveal");
    call("POST", reveal.clone(), Value::Null, 403, false).await;
    let (headers, opened) = call("POST", reveal, Value::Null, 200, true).await;
    assert_eq!(headers["cache-control"], "no-store");
    assert!(opened["password"] == password);
    call(
        "GET",
        "/api/v1/am/stores/20000000-0000-0000-0000-000000000002/hardware".into(),
        Value::Null,
        404,
        true,
    )
    .await;
}
