use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{StatusCode, header::AUTHORIZATION},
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
    let state = AppState {
        vault: Arc::clone(&vault),
        api_token: config.api_token.filter(|t| !t.is_empty()).map(Arc::new),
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

    let protected = Router::new()
        .route("/api/v1/overview", get(api_overview))
        .nest_service("/mcp", mcp_service)
        .layer(middleware::from_fn_with_state(state.clone(), bearer_auth));

    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .merge(protected)
        .with_state(state)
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

async fn api_overview(State(state): State<AppState>) -> Response {
    let vault = Arc::clone(&state.vault);
    let res = tokio::task::spawn_blocking(move || {
        Ok::<_, bitop_core::VaultError>((vault.stats()?, vault.para_overview()?))
    })
    .await;

    match res {
        Ok(Ok((stats, para))) => Json(serde_json::json!({
            "stats": stats,
            "para": para,
        }))
        .into_response(),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorBody {
                error: "failed to load vault overview",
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Method;
    use tempfile::TempDir;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_auth_and_mcp_initialize_work_end_to_end() {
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

        // /healthz bypasses auth
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // /readyz bypasses auth
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/readyz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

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

        // Send notifications/initialized + tools/list + capture_inbox tool call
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
        assert!(res.status().is_success(), "initialized notification failed: {}", res.status());

        let mut list_req = Request::builder()
            .method(Method::POST)
            .uri("/mcp")
            .header("host", "localhost:8080")
            .header("authorization", "Bearer secret-token")
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream");
        if let Some(ref sid) = session_id {
            list_req = list_req.header("mcp-session-id", sid);
        }
        let res = app
            .clone()
            .oneshot(
                list_req
                    .body(Body::from(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let list_body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let list_str = String::from_utf8_lossy(&list_body);
        assert!(list_str.contains("capture_inbox"), "missing capture_inbox tool: {list_str}");
        assert!(list_str.contains("edit_section"), "missing edit_section tool: {list_str}");
        assert!(list_str.contains("archive_note"), "missing archive_note tool: {list_str}");

        // Invoke capture_inbox over MCP HTTP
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
        let call_str = String::from_utf8_lossy(&call_body);
        assert!(call_str.contains("00-inbox/"), "expected inbox path in tool response: {call_str}");
    }
}
