//! Gunakan alamat bridge milik host pengujian. Tidak ada permintaan ke HRIS riil.
use axum::{
    extract::{Form, Query},
    http::HeaderMap,
    routing::{get, post},
    Router,
};
use osc_rest::{
    domain::traits::hris_repository::{HrisAuthResult, HrisClient, HrisError},
    infrastructure::hris_client::HrisClientImpl,
};
use std::{collections::HashMap, net::Ipv4Addr};
use tokio::net::TcpListener;

type Fields = HashMap<String, String>;
fn simulated_response(fields: Fields) -> &'static str {
    if fields.len() == 2
        && fields.get("uLogin").is_some_and(|v| v == "fixture+test")
        && fields.get("uPaswd").is_some_and(|v| v == "a &?/+#%")
    {
        "<string>1|---|QA</string>"
    } else {
        "<string>0|---|NONE</string>"
    }
}

#[tokio::test]
#[ignore = "Memerlukan alamat privat lokal NAX_TEST_HRIS_BIND"]
async fn multiple_companies_use_their_configured_asmx_method() {
    let ip: Ipv4Addr = std::env::var("NAX_TEST_HRIS_BIND")
        .unwrap()
        .parse()
        .unwrap();
    assert!(ip.is_private());
    let listener = TcpListener::bind((ip, 0)).await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let routes = Router::new()
        .route(
            "/a/Login.asmx/CheckLogin",
            get(
                |headers: HeaderMap, Query(fields): Query<Fields>| async move {
                    assert_eq!(headers.get("cache-control").unwrap(), "no-store");
                    simulated_response(fields)
                },
            ),
        )
        .route(
            "/b/Login.asmx/CheckLogin",
            get(|Query(fields): Query<Fields>| async move { simulated_response(fields) }),
        )
        .route(
            "/c/Login.asmx/CheckLogin",
            post(|Form(fields): Form<Fields>| async move { simulated_response(fields) }),
        )
        .route(
            "/d/Login.asmx/CheckLogin",
            get(|| async { axum::response::Redirect::temporary("/b/Login.asmx/CheckLogin") }),
        );
    let task = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
    let url = |code: &str| format!("{origin}/{code}/Login.asmx/CheckLogin");
    let client = HrisClientImpl::new([
        format!("GET {}", url("a")),
        format!("GET {}", url("b")),
        url("c"),
        format!("GET {}", url("d")),
    ]);
    for company in ["a", "b", "c"] {
        assert_eq!(
            client
                .verify_credentials(&url(company), "fixture+test", "a &?/+#%")
                .await,
            Ok(HrisAuthResult::Accepted { employee_id: None })
        );
        assert_eq!(
            client
                .verify_credentials(&url(company), "fixture+test", "wrong")
                .await,
            Ok(HrisAuthResult::Rejected)
        );
    }
    assert_eq!(
        client
            .verify_credentials(&url("d"), "fixture", "wrong")
            .await,
        Err(HrisError::InvalidResponse)
    );
    assert_eq!(
        client
            .verify_credentials(&url("other"), "fixture", "wrong")
            .await,
        Err(HrisError::UnsafeEndpoint)
    );
    task.abort();
}
