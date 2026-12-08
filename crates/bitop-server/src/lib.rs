pub mod api;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{
        HeaderValue, StatusCode,
        header::{AUTHORIZATION, HOST, ORIGIN},
    },
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use bitop_core::Vault;
use bitop_mcp::BitopMcpServer;
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde::Serialize;
use tokio_util::sync::CancellationToken;
use topcoat::router::tower::TowerService;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppConfig {
    pub api_token: Option<String>,
    pub allowed_hosts: AllowedHosts,
    pub cancellation_token: CancellationToken,
}

#[derive(Clone, Debug)]
pub enum AllowedHosts {
    Any,
    List(Vec<String>),
}

impl AllowedHosts {
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::List(vec![
                "localhost".into(),
                "127.0.0.1".into(),
                "::1".into(),
            ]);
        };
        if val == "*" {
            return Self::Any;
        }
        let items: Vec<String> = val
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if items.is_empty() {
            Self::Any
        } else {
            Self::List(items)
        }
    }
}

#[derive(Clone)]
struct AppState {
    vault: Arc<Vault>,
    api_token: Option<Arc<String>>,
    allowed_hosts: AllowedHosts,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
}

#[derive(Serialize)]
struct ReadyResponse {
    status: &'static str,
    note_count: usize,
    para_enabled: bool,
}

#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
}

pub fn build_router(vault: Arc<Vault>, config: AppConfig) -> Router {
    let api_token_opt = config.api_token.filter(|t| !t.is_empty());
    let state = AppState {
        vault: Arc::clone(&vault),
        api_token: api_token_opt.clone().map(Arc::new),
        allowed_hosts: config.allowed_hosts.clone(),
    };

    let mut mcp_cfg = StreamableHttpServerConfig::default()
        .with_json_response(true)
        .with_cancellation_token(config.cancellation_token);

    mcp_cfg = match config.allowed_hosts {
        AllowedHosts::Any => mcp_cfg.disable_allowed_hosts(),
        AllowedHosts::List(hosts) => mcp_cfg.with_allowed_hosts(hosts),
    };

    let mcp_vault = Arc::clone(&vault);
    let mcp_service = StreamableHttpService::new(
        move || Ok(BitopMcpServer::new(Arc::clone(&mcp_vault))),
        Arc::new(LocalSessionManager::default()),
        mcp_cfg,
    );

    let mcp_router = Router::new()
        .nest_service("/mcp", mcp_service)
        .layer(middleware::from_fn_with_state(state.clone(), mcp_origin_guard));

    let protected_api_and_mcp = Router::new()
        .nest("/api/v1", api::router(Arc::clone(&vault)))
        .merge(mcp_router)
        .layer(middleware::from_fn_with_state(state.clone(), bearer_auth));

    let topcoat_router = bitop_web::router(Arc::clone(&vault), api_token_opt);

    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .with_state(state)
        .merge(protected_api_and_mcp)
        .fallback_service(TowerService::new(topcoat_router))
        .layer(middleware::from_fn(security_headers))
        .layer(TraceLayer::new_for_http())
}

async fn healthz() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

async fn readyz(State(state): State<AppState>) -> Response {
    let vault = Arc::clone(&state.vault);
    let res = tokio::task::spawn_blocking(move || vault.stats()).await;
    match res {
        Ok(Ok(stats)) => (
            StatusCode::OK,
            Json(ReadyResponse {
                status: "ready",
                note_count: stats.note_count,
                para_enabled: state.vault.config().para.enabled,
            }),
        )
            .into_response(),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorBody {
                error: "vault index unavailable",
            }),
        )
            .into_response(),
    }
}

async fn bearer_auth(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let Some(expected) = state.api_token.as_deref() else {
        return next.run(req).await;
    };

    let provided = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));

    match provided {
        Some(token) if constant_time_eq(token.as_bytes(), expected.as_bytes()) => {
            next.run(req).await
        }
        _ => (
            StatusCode::UNAUTHORIZED,
            Json(ErrorBody {
                error: "missing or invalid bearer token",
            }),
        )
            .into_response(),
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Reject cross-origin browser requests to `/mcp` (DNS rebinding / CSRF defense per MCP Streamable HTTP spec).
/// Non-browser clients that omit `Origin` are permitted.
async fn mcp_origin_guard(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let Some(origin) = req.headers().get(ORIGIN).and_then(|v| v.to_str().ok()) else {
        return next.run(req).await;
    };
    let origin_host = extract_origin_host(origin);
    let req_host = req
        .headers()
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .map(strip_port);

    let same_host = origin_host
        .as_deref()
        .zip(req_host)
        .is_some_and(|(o, h)| o.eq_ignore_ascii_case(h));

    let in_allowlist = match (&state.allowed_hosts, origin_host.as_deref()) {
        (AllowedHosts::Any, Some(_)) => same_host,
        (AllowedHosts::List(hosts), Some(oh)) => {
            same_host || hosts.iter().any(|h| strip_port(h).eq_ignore_ascii_case(oh))
        }
        _ => false,
    };

    if !in_allowlist {
        return (
            StatusCode::FORBIDDEN,
            Json(ErrorBody {
                error: "cross-origin MCP request rejected",
            }),
        )
            .into_response();
    }
    next.run(req).await
}

fn extract_origin_host(origin: &str) -> Option<String> {
    let rest = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    let host = strip_port(authority);
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

fn strip_port(host: &str) -> &str {
    if let Some(bracketed) = host.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or(host)
    } else {
        host.split(':').next().unwrap_or(host)
    }
}

/// Attach strict security headers to all HTTP responses (XSS, MIME sniffing, clickjacking defense).
async fn security_headers(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https: http:; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'",
        ),
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Method;
    use tempfile::TempDir;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_auth_api_topcoat_and_mcp_work_end_to_end() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let app = build_router(
            vault,
            AppConfig {
                api_token: Some("secret-token".into()),
                allowed_hosts: AllowedHosts::Any,
                cancellation_token: CancellationToken::new(),
            },
        );

        // /healthz & /readyz bypass auth
        let res = app
            .clone()
            .oneshot(Request::builder().uri("/healthz").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let res = app
            .clone()
            .oneshot(Request::builder().uri("/readyz").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // Topcoat web redirects unauthenticated browser requests to /login
        let res = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        assert_eq!(res.headers().get("location").unwrap(), "/login");

        // /login renders Topcoat sign-in page
        let res = app
            .clone()
            .oneshot(Request::builder().uri("/login").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let login_body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&login_body).contains("Unlock Vault"));

        // Authenticated / redirects to /welcome on an empty vault, and /welcome renders the Obsidian workspace
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header("authorization", "Bearer secret-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        assert_eq!(res.headers().get("location").unwrap(), "/welcome");

        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/welcome")
                    .header("authorization", "Bearer secret-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let dash_body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let dash_str = String::from_utf8_lossy(&dash_body);
        assert!(dash_str.contains("File explorer"));

        // REST API create + read + search + activity
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/notes")
                    .header("authorization", "Bearer secret-token")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r##"{"path":"10-projects/api-test","content":"# API Test\n\n## Dup\n\nFirst\n\n## Dup\n\nSecond\n\n### Child\n\nChild body\n\nHello REST #api"}"##,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);

        // REST POST /api/v1/notes/section/{path} honors occurrence + include_subsections!
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/notes/section/10-projects/api-test.md")
                    .header("authorization", "Bearer secret-token")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r##"{"heading":"Dup","content":"Replaced subtree","mode":"replace","occurrence":2,"include_subsections":true}"##,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let sec_body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let sec_str = String::from_utf8_lossy(&sec_body);
        assert!(sec_str.contains("First"));
        assert!(sec_str.contains("Replaced subtree"));
        assert!(!sec_str.contains("Child body"));

        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/activity")
                    .header("authorization", "Bearer secret-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let act_body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&act_body).contains("API Test"));

        // /mcp rejects missing token
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/mcp")
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"0.1"}}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

        // /mcp succeeds with valid bearer token
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/mcp")
                    .header("host", "localhost:8080")
                    .header("authorization", "Bearer secret-token")
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"0.1"}}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        let session_id = res
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body_bytes = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let body_str = String::from_utf8_lossy(&body_bytes);
        assert_eq!(status, StatusCode::OK, "unexpected response: {body_str}");
        assert!(body_str.contains("bitop-notes"), "missing server info: {body_str}");

        let mut init_notif = Request::builder()
            .method(Method::POST)
            .uri("/mcp")
            .header("host", "localhost:8080")
            .header("authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream");
        if let Some(ref sid) = session_id {
            init_notif = init_notif.header("mcp-session-id", sid);
        }
        let res = app
            .clone()
            .oneshot(
                init_notif
                    .body(Body::from(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(res.status().is_success());

        let mut call_req = Request::builder()
            .method(Method::POST)
            .uri("/mcp")
            .header("host", "localhost:8080")
            .header("authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream");
        if let Some(ref sid) = session_id {
            call_req = call_req.header("mcp-session-id", sid);
        }
        let res = app
            .clone()
            .oneshot(
                call_req
                    .body(Body::from(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"capture_inbox","arguments":{"title":"K8s MCP Smoke Test","content":"Captured over Streamable HTTP!","tags":["k8s"]}}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let call_body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&call_body).contains("00-inbox/"));
    }
}
