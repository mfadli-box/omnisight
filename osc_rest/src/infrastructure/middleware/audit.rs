use std::{
    net::{IpAddr, SocketAddr},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use axum::{
    extract::{ConnectInfo, MatchedPath, Request, State},
    http::{header, HeaderMap, Method},
    middleware::{self, Next},
    response::Response,
    Extension, Router,
};
use chrono::Utc;
use tokio::{sync::mpsc, task::JoinHandle, time};
use uuid::Uuid;

use crate::{
    application::use_cases::audit::capture,
    domain::{entities::audit::AuditEvent, ActivityAudit, AuditRepository as LegacyAudit},
    infrastructure::repositories::audit_repo::AuditRepository,
};

const QUEUE_CAPACITY: usize = 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);

type LegacyEvent = (Arc<dyn LegacyAudit>, ActivityAudit);

#[derive(Clone)]
pub struct AuditQueue {
    trail: mpsc::Sender<AuditEvent>,
    activity: mpsc::Sender<LegacyEvent>,
    dropped: Arc<AtomicU64>,
    trusted_proxies: Arc<[IpAddr]>,
}

impl AuditQueue {
    pub fn start(
        repository: Arc<AuditRepository>,
        trusted_proxies: Vec<IpAddr>,
    ) -> (Self, JoinHandle<()>) {
        let (queue, mut trail, mut activity) = Self::channel(QUEUE_CAPACITY, trusted_proxies);
        // Trafik baca yang masih tercatat pada log_activity tidak memakai kapasitas SM03.
        let task = tokio::spawn(async move {
            let trail_worker = async {
                while let Some(event) = trail.recv().await {
                    store_event(&repository, event).await;
                }
            };
            let activity_worker = async {
                while let Some((repository, event)) = activity.recv().await {
                    let correlation_id = event.correlation_id;
                    if !matches!(
                        time::timeout(WRITE_TIMEOUT, repository.activity(event)).await,
                        Ok(Ok(()))
                    ) {
                        tracing::error!(%correlation_id, "audit activity could not be recorded");
                    }
                }
            };
            tokio::join!(trail_worker, activity_worker);
        });
        (queue, task)
    }

    fn channel(
        capacity: usize,
        trusted_proxies: Vec<IpAddr>,
    ) -> (
        Self,
        mpsc::Receiver<AuditEvent>,
        mpsc::Receiver<LegacyEvent>,
    ) {
        let (trail, trail_receiver) = mpsc::channel(capacity);
        let (activity, activity_receiver) = mpsc::channel(capacity);
        (
            Self {
                trail,
                activity,
                dropped: Arc::default(),
                trusted_proxies: trusted_proxies.into(),
            },
            trail_receiver,
            activity_receiver,
        )
    }

    fn report_drop(&self, stream: &'static str) {
        let dropped = self.dropped.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if dropped.is_power_of_two() {
            tracing::error!(dropped, stream, "audit queue full or closed");
        }
    }

    pub(crate) fn activity(&self, repository: Arc<dyn LegacyAudit>, event: ActivityAudit) {
        if self.activity.try_send((repository, event)).is_err() {
            self.report_drop("log_activity");
        }
    }

    pub fn layer(self, router: Router) -> Router {
        router
            .layer(Extension(self.clone()))
            .layer(middleware::from_fn_with_state(self, audit_middleware))
    }
}

async fn store_event(repository: &AuditRepository, event: AuditEvent) {
    for attempt in 0..2 {
        let error = match time::timeout(WRITE_TIMEOUT, repository.insert(&event)).await {
            Ok(Ok(())) => return,
            Ok(Err(error)) => Some(error),
            Err(_) => None,
        };
        let sqlstate = error
            .as_ref()
            .and_then(sqlx::Error::as_database_error)
            .and_then(|source| source.code());
        let retryable = matches!(
            error,
            None | Some(sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut)
        ) || matches!(
            sqlstate.as_deref(),
            Some("40001" | "40P01" | "57P01" | "57P03")
        );
        if !retryable || attempt == 1 {
            tracing::error!(log_id = %event.log_id, ?sqlstate, timed_out = error.is_none(), "audit trail insert failed");
            return;
        }
        time::sleep(Duration::from_millis(25)).await;
    }
}

async fn audit_middleware(
    State(queue): State<AuditQueue>,
    request: Request,
    next: Next,
) -> Response {
    let Some(route) = request
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str)
    else {
        return next.run(request).await;
    };
    let Some((action_type, module_code)) = classify(request.method(), route) else {
        return next.run(request).await;
    };
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    let ip_address = client_ip(request.headers(), peer, &queue.trusted_proxies);
    let user_agent = request
        .headers()
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(256).collect());
    let resource_id = route
        .split('/')
        .zip(request.uri().path().split('/'))
        .find_map(|(template, segment)| {
            // Mutasi perusahaan lintas tenant hanya mengekspos metadata pada tenant sesi.
            if template.starts_with('{') && !route.starts_with("/api/v1/companies/") {
                Uuid::parse_str(segment).ok()
            } else {
                None
            }
        })
        .map_or_else(|| route.to_owned(), |id| id.to_string());

    let started = Instant::now();
    let (response, captured) = capture(next.run(request)).await;
    if let Some((company_id, user_id)) = captured.actor {
        let (resource_id, old_state, new_state) =
            captured.change.map_or((resource_id, None, None), |change| {
                (change.resource_id, change.old_state, change.new_state)
            });
        let event = AuditEvent {
            log_id: Uuid::new_v4(),
            company_id,
            user_id,
            action_type,
            module_code,
            resource_id,
            old_state,
            new_state,
            ip_address,
            user_agent,
            duration_ms: i32::try_from(started.elapsed().as_millis()).unwrap_or(i32::MAX),
            http_status: response.status().as_u16() as i16,
            created_at: Utc::now(),
        };
        if queue.trail.try_send(event).is_err() {
            queue.report_drop("log_audit_trail");
        }
    }
    response
}

fn classify(method: &Method, route: &str) -> Option<(&'static str, &'static str)> {
    // Perubahan akses area dan kredensial agen dicatat dalam transaksi yang sama di PostgreSQL.
    if route == "/api/v1/users/{id}/area-access"
        || route == "/api/v1/telemetry/agents"
        || route.starts_with("/api/v1/telemetry/agents/")
    {
        return None;
    }
    let action = match *method {
        Method::GET if route == "/api/v1/siem/blacklist-archives/{id}/download" => "EXECUTE",
        Method::POST if matches!(route, "/api/v1/auth/login" | "/api/v1/auth/mfa/verify") => {
            "LOGIN"
        }
        Method::POST
            if route.ends_with("/invoke")
                || matches!(
                    route,
                    "/api/v1/gateway/nginx/test-config"
                        | "/api/v1/gateway/nginx/reload"
                        | "/api/v1/gateway/nginx/hosts/{id}/ssl"
                        | "/api/v1/auth/logout"
                        | "/api/v1/auth/refresh"
                ) =>
        {
            "EXECUTE"
        }
        Method::POST => "CREATE",
        Method::PUT | Method::PATCH => "UPDATE",
        Method::DELETE => "DELETE",
        _ => return None,
    };
    let module = match route.trim_start_matches("/api/v1/").split('/').next()? {
        "companies" | "areas" => "SM00",
        "users" => "SM01",
        "roles" => "SM02",
        "tickets" => "TC01",
        "reports" => "RP01",
        "siem" => "SC01",
        "gateway" if route.starts_with("/api/v1/gateway/mcp/") => "GW01",
        "gateway" if route.starts_with("/api/v1/gateway/nginx/") => "NM01",
        "cmdb" if route.starts_with("/api/v1/cmdb/stores") => "AM05",
        _ => "SM03",
    };
    Some((action, module))
}

fn client_ip(headers: &HeaderMap, peer: Option<IpAddr>, trusted: &[IpAddr]) -> Option<IpAddr> {
    let peer = peer?.to_canonical();
    if !trusted.contains(&peer) {
        return Some(peer);
    }
    let mut parsed = Vec::new();
    for header in headers.get_all("x-forwarded-for") {
        let Ok(header) = header.to_str() else {
            return Some(peer);
        };
        for hop in header.split(',') {
            let Ok(ip) = hop.trim().parse::<IpAddr>() else {
                return Some(peer);
            };
            if parsed.len() == 16 {
                return Some(peer);
            }
            parsed.push(ip.to_canonical());
        }
    }
    parsed
        .into_iter()
        .rev()
        .find(|ip| !trusted.contains(ip))
        .or(Some(peer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::StatusCode, routing::post};
    use tower::ServiceExt;

    async fn mutation() -> StatusCode {
        crate::application::use_cases::audit::identify(Uuid::nil(), Some(Uuid::nil()));
        StatusCode::CREATED
    }

    fn mutation_request() -> Request {
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/users")
            .header(header::USER_AGENT, "audit fixture")
            .header("x-forwarded-for", "192.0.2.55")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1234))))
            .body(Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn audit_full_queue_preserves_http_response_and_original_event() {
        let (queue, mut receiver, _activity) = AuditQueue::channel(1, vec![]);
        let app = queue
            .clone()
            .layer(Router::new().route("/api/v1/users", post(mutation)));
        for _ in 0..2 {
            let response = app.clone().oneshot(mutation_request()).await.unwrap();
            assert_eq!(response.status(), StatusCode::CREATED);
        }
        assert_eq!(queue.dropped.load(Ordering::Relaxed), 1);
        let event = receiver.recv().await.expect("expected audit event");
        assert_eq!(event.ip_address, Some("127.0.0.1".parse().unwrap()));
        assert_eq!(event.user_agent.as_deref(), Some("audit fixture"));
        assert_eq!(event.action_type, "CREATE");
        assert_eq!(event.module_code, "SM01");
        assert_eq!(event.http_status, 201);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn audit_forwarded_ip_uses_nearest_untrusted_hop_and_rejects_malformed_values() {
        let peer = Some("127.0.0.1".parse().unwrap());
        let trusted = ["127.0.0.1".parse().unwrap(), "192.0.2.2".parse().unwrap()];
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            "192.0.2.9, 192.0.2.5, 192.0.2.2".parse().unwrap(),
        );
        assert_eq!(
            client_ip(&headers, peer, &trusted),
            Some("192.0.2.5".parse().unwrap())
        );
        headers.insert("x-forwarded-for", "192.0.2.9, broken".parse().unwrap());
        assert_eq!(client_ip(&headers, peer, &trusted), peer);
    }

    #[tokio::test]
    async fn audit_middleware_p95_stays_under_two_milliseconds() {
        let (queue, mut receiver, _activity) = AuditQueue::channel(1, vec![]);
        let handler = Router::new().route("/api/v1/users", post(mutation));
        let app = queue.layer(handler.clone());
        let mut samples = Vec::with_capacity(2000);
        let mut baseline = Vec::with_capacity(2000);
        for _ in 0..2000 {
            let request = mutation_request();
            let started = Instant::now();
            handler.clone().oneshot(request).await.unwrap();
            baseline.push(started.elapsed());

            let request = mutation_request();
            let started = Instant::now();
            app.clone().oneshot(request).await.unwrap();
            samples.push(started.elapsed());
            assert!(receiver.try_recv().is_ok());
        }
        samples.sort_unstable();
        baseline.sort_unstable();
        let p95 = samples[1899];
        eprintln!(
            "audit request p95={p95:?}, baseline p95={:?}",
            baseline[1899]
        );
        assert!(p95 < Duration::from_millis(2));
    }
}
