use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;
use uuid::Uuid;

use super::*;

#[tokio::test]
async fn dms_routes_require_tenant_and_authenticated_session() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/dms")
        .unwrap();
    let db = Arc::new(PgAuthRepository(pool.clone()));
    let security = Arc::new(Crypto::new(&[7; 32], &[5; 32]).unwrap());
    let auth = Arc::new(AuthService {
        users: db.clone(),
        hris: Arc::new(HrisClientImpl::new(Vec::new())),
        audit: db.clone(),
        sessions: db,
        security: security.clone(),
    });
    let rbac = Arc::new(RbacService {
        store: Arc::new(RbacRepository(pool.clone())),
        passwords: security,
    });
    let app = dms_router(
        auth,
        rbac,
        Arc::new(DmsService::new(DmsRepository(pool), None)),
    );
    let id = Uuid::new_v4();
    for (method, route) in [
        (Method::GET, "documents".to_owned()),
        (Method::POST, "documents".to_owned()),
        (Method::POST, format!("documents/{id}/versions")),
        (Method::POST, format!("documents/{id}/approve")),
        (Method::GET, format!("documents/{id}/download")),
        (Method::GET, format!("documents/{id}/history")),
    ] {
        let path = format!("/api/v1/dms/{route}");
        for (company, expected) in [
            (None, StatusCode::FORBIDDEN),
            (Some(id), StatusCode::UNAUTHORIZED),
        ] {
            let mut request = Request::builder().method(method.clone()).uri(&path);
            if let Some(company) = company {
                request = request.header("x-company-id", company.to_string());
            }
            let response = app
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), expected, "{method} {path}");
        }
    }
}
