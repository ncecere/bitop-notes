use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use bitop_core::Vault;
use bitop_server::{AllowedHosts, AppConfig, build_router};
use clap::Parser;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "bitop-server", about = "Bitop Notes backend and MCP server")]
struct Cli {
    /// Path to the Markdown vault directory.
    #[arg(long, env = "BITOP_VAULT_PATH", default_value = "./vault")]
    vault: PathBuf,

    /// Address to bind the HTTP server to.
    #[arg(long, env = "BITOP_BIND_ADDR", default_value = "0.0.0.0:8080")]
    bind: SocketAddr,

    /// Optional bearer token protecting /mcp and /api/* endpoints.
    #[arg(long, env = "BITOP_API_TOKEN")]
    api_token: Option<String>,

    /// Allowed Host headers for MCP Streamable HTTP (comma-separated, or `*` behind an ingress).
    #[arg(long, env = "BITOP_ALLOWED_HOSTS")]
    allowed_hosts: Option<String>,

    /// Watch the vault directory for external file edits.
    #[arg(long, env = "BITOP_WATCH", default_value_t = true)]
    watch: bool,

    /// Emit logs as structured JSON (recommended in Kubernetes).
    #[arg(long, env = "BITOP_JSON_LOGS", default_value_t = false)]
    json_logs: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    init_tracing(cli.json_logs);

    let vault = Vault::open(&cli.vault)
        .with_context(|| format!("failed to open vault at {}", cli.vault.display()))?;

    let _watcher = if cli.watch {
        match vault.start_watcher() {
            Ok(w) => Some(w),
            Err(err) => {
                warn!(error = %err, "continuing without filesystem watcher");
                None
            }
        }
    } else {
        None
    };

    if cli.api_token.as_deref().unwrap_or("").is_empty() {
        warn!("BITOP_API_TOKEN is not set; /mcp and /api/* endpoints are unauthenticated");
    }

    let allowed_hosts = AllowedHosts::parse(cli.allowed_hosts.as_deref());
    let ct = CancellationToken::new();

    let app = build_router(
        vault,
        AppConfig {
            api_token: cli.api_token,
            allowed_hosts: allowed_hosts.clone(),
            cancellation_token: ct.clone(),
        },
    );

    let listener = TcpListener::bind(cli.bind)
        .await
        .with_context(|| format!("failed to bind to {}", cli.bind))?;

    info!(
        bind = %cli.bind,
        vault = %cli.vault.display(),
        allowed_hosts = ?allowed_hosts,
        "bitop-server listening (MCP at /mcp, health at /healthz, ready at /readyz)"
    );

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(ct))
        .await
        .context("HTTP server exited with error")?;

    info!("bitop-server shut down cleanly");
    Ok(())
}

fn init_tracing(json_logs: bool) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("bitop_server=info,bitop_mcp=info,bitop_core=info,tower_http=info"));

    if json_logs {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
}

async fn shutdown_signal(ct: CancellationToken) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sigterm) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sigterm.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => info!("received SIGINT, shutting down"),
        _ = terminate => info!("received SIGTERM, shutting down"),
    }

    ct.cancel();
}
