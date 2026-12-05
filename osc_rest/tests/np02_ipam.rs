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
#[ignore = "Memerlukan basis data uji sementara dengan seed dan grant NP02"]
async fn subnet_allocation_flow() {
    let db = PgPool::connect(&std::env::var("NP02_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let mut secret = [0; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut secret).unwrap();
    let app = osc_rest::api::ipam::router(db.clone(), &STANDARD.encode(secret)).unwrap();
    let token = {
        encode(&Header::default(), &json!({
        "user_id":"40000000-0000-0000-0000-000000000001","company_id":"00000000-0000-0000-0000-000000000001",
        "role_id":"30000000-0000-0000-0000-000000000001","exp":4102444800_i64,
        "permissions":{"NP02":{"can_read":true,"can_create":true,"can_update":true,"can_delete":true,"can_execute":false}}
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

    let subnet = sqlx::query_scalar::<_,uuid::Uuid>("INSERT INTO dat_ip_subnet(company_id,subnet_name,cidr_prefix,gateway_ip)
        VALUES ('00000000-0000-0000-0000-000000000001','Uji','192.0.2.0/29','192.0.2.1') RETURNING subnet_id")
        .fetch_one(&db).await.unwrap();
    let path = format!("/api/v1/np/ipam/subnets/{subnet}");
    let available = format!("{path}/available");
    let alloc = format!("{path}/allocations");
    assert_eq!(
        check("GET", available.clone(), Value::Null, 200).await["available_ip"],
        "192.0.2.2"
    );
    for invalid in [
        "192.0.2.0",
        "192.0.2.1",
        "192.0.2.7",
        "192.0.2.8",
        "::1",
        "192.0.2.2/24",
    ] {
        check("POST", alloc.clone(), json!({"ip_address":invalid}), 422).await;
    }
    check(
        "POST",
        alloc.clone(),
        json!({"ip_address":"192.0.2.2","mac_address":"invalid"}),
        422,
    )
    .await;
    let claim = |mac| {
        call(
            "POST",
            alloc.clone(),
            json!({"ip_address":"192.0.2.2","mac_address":mac}),
        )
    };
    let (a, b) = tokio::join!(claim("020000000001"), claim("020000000002"));
    let mut results = [a.0, b.0];
    results.sort();
    assert_eq!(results, [201, 409]);
    let winner = if a.0 == 201 {
        "02:00:00:00:00:01"
    } else {
        "02:00:00:00:00:02"
    };
    let list = check(
        "GET",
        format!("{alloc}?mac_address={winner}"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(list[0]["mac_address"], winner);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(
        check("GET", available.clone(), Value::Null, 200).await["available_ip"],
        "192.0.2.3"
    );
    let item = format!("{alloc}/192.0.2.2");
    check("PATCH", item.clone(), json!({"status":"RESERVED"}), 204).await;
    check("PATCH", item, json!({"status":"FREE"}), 204).await;
    assert_eq!(
        check("GET", available, Value::Null, 200).await["available_ip"],
        "192.0.2.2"
    );
    check(
        "POST",
        alloc,
        json!({"ip_address":"192.0.2.2","mac_address":"020000000003"}),
        201,
    )
    .await;

    for (cidr, gateway, expected) in [
        ("::/0", "::", Some("::1")),
        (
            "ffff:ffff:ffff:ffff:ffff:ffff:ffff:fffe/127",
            "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            Some("ffff:ffff:ffff:ffff:ffff:ffff:ffff:fffe"),
        ),
        ("198.51.100.0/31", "198.51.100.0", Some("198.51.100.1")),
        ("203.0.113.255/32", "203.0.113.255", None),
    ] {
        let id=sqlx::query_scalar::<_,uuid::Uuid>("INSERT INTO dat_ip_subnet(company_id,subnet_name,cidr_prefix,gateway_ip)
          VALUES ('00000000-0000-0000-0000-000000000001','Uji',$1::text::cidr,$2::text::inet) RETURNING subnet_id")
          .bind(cidr).bind(gateway).fetch_one(&db).await.unwrap();
        let base = format!("/api/v1/np/ipam/subnets/{id}");
        let free = check("GET", format!("{base}/available"), Value::Null, 200).await;
        assert_eq!(free["available_ip"], json!(expected));
        if let Some(ip) = expected {
            check(
                "POST",
                format!("{base}/allocations"),
                json!({"ip_address":ip}),
                201,
            )
            .await;
            if cidr != "::/0" {
                assert!(
                    check("GET", format!("{base}/available"), Value::Null, 200).await
                        ["available_ip"]
                        .is_null()
                );
            }
        }
    }
}
