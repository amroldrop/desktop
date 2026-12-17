pub mod auth_handlers;
pub mod transfer_handlers;
pub mod ws;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post};
use axum::Router;
use axum_server::Handle;
use tokio::task::JoinHandle;

use crate::commands::state::AppState;
use crate::error::DropLinkError;
use crate::security::TlsIdentity;
use crate::web_receiver;

pub struct RunningServer {
    pub addr: SocketAddr,
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
    pub started_at: u64,
    pub handle: Handle,
    pub task: JoinHandle<()>,
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let upload_router = Router::new()
        .route(
            "/api/v1/transfers/{id}/upload",
            post(transfer_handlers::upload_transfer_handler),
        )
        .route(
            "/receiver/upload",
            post(web_receiver::receiver_upload_handler),
        )
        .layer(DefaultBodyLimit::disable());

    Router::new()
        // Public endpoints
        .route("/api/v1/health", get(auth_handlers::health_handler))
        .route("/api/v1/pair", post(auth_handlers::pair_handler))
        .route("/api/v1/reconnect", post(auth_handlers::reconnect_handler))
        // Opt-in PIN-gated Web Receiver
        .route("/receiver", get(web_receiver::receiver_page_handler))
        // WebSocket endpoint (accepts Authorization: Bearer or ?token=)
        .route("/api/v1/events", get(ws::ws_events_handler))
        // Protected session & device management
        .route("/api/v1/session", get(auth_handlers::session_handler))
        .route("/api/v1/devices", get(auth_handlers::list_devices_handler))
        .route(
            "/api/v1/devices/{id}",
            delete(auth_handlers::revoke_device_handler),
        )
        // Protected clipboard, links, and folder sync foundation
        .route(
            "/api/v1/clipboard",
            get(auth_handlers::get_clipboard_handler)
                .post(auth_handlers::post_clipboard_handler),
        )
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
        .route(
            "/api/v1/links",
            get(auth_handlers::list_links_handler).post(auth_handlers::post_link_handler),
        )
        .route(
            "/api/v1/sync/manifest",
            get(auth_handlers::get_sync_manifest_handler),
        )
        .route(
            "/api/v1/sync/rules",
            post(auth_handlers::upsert_sync_rule_handler),
        )
        .route(
            "/api/v1/sync/rules/{id}",
            delete(auth_handlers::delete_sync_rule_handler),
        )
        .route(
            "/api/v1/sync/rules/{id}/toggle",
            post(auth_handlers::toggle_sync_rule_handler),
        )
        .route(
            "/api/v1/sync/rules/{id}/trigger",
            post(auth_handlers::trigger_sync_rule_handler),
        )
        .route(
            "/api/v1/sync/rules/{id}/complete",
            post(auth_handlers::complete_sync_rule_handler),
        )
        // Protected transfers
        .route(
            "/api/v1/transfers",
            post(transfer_handlers::create_transfer_handler)
                .get(transfer_handlers::list_transfers_handler),
        )
        .route(
            "/api/v1/transfers/{id}",
            get(transfer_handlers::get_transfer_handler)
                .delete(transfer_handlers::delete_transfer_handler),
        )
        .route(
            "/api/v1/transfers/{id}/cancel",
            post(transfer_handlers::cancel_transfer_handler),
        )
        .route(
            "/api/v1/transfers/{id}/pause",
            post(transfer_handlers::pause_transfer_handler),
        )
        .route(
            "/api/v1/transfers/{id}/resume",
            post(transfer_handlers::resume_transfer_handler),
        )
        .route(
            "/api/v1/transfers/{id}/retry",
            post(transfer_handlers::retry_transfer_handler),
        )
        .route(
            "/api/v1/transfers/{id}/download",
            get(transfer_handlers::download_transfer_handler),
        )
        .merge(upload_router)
        .with_state(state)
}

/// Spawns the Axum HTTPS server using `axum-server` + `rustls` and waits until the socket
/// is bound (returning the actual `SocketAddr` even when `port == 0` is passed in tests).
pub async fn spawn_https_server(
    state: Arc<AppState>,
    bind_ip: IpAddr,
    port: u16,
    advertised_host: String,
    tls: TlsIdentity,
    started_at: u64,
) -> Result<RunningServer, DropLinkError> {
    let rustls_config = tls.to_rustls_config().await?;
    let router = build_router(state.clone());
    let bind_addr = SocketAddr::new(bind_ip, port);
    let handle = Handle::new();
    let server_handle = handle.clone();
    let fingerprint = tls.fingerprint.clone();

    let task = tokio::spawn(async move {
        let res = axum_server::bind_rustls(bind_addr, rustls_config)
            .handle(server_handle)
            .serve(router.into_make_service())
            .await;

        if let Err(err) = res {
            tracing::error!("DropLink HTTPS server terminated with error: {err}");
            state
                .events
                .emit_server_error("NETWORK_ERROR", &format!("HTTPS server error: {err}"));
        }
    });

    let listening_addr = handle.listening().await.ok_or_else(|| {
        DropLinkError::Network(format!("Failed to bind HTTPS server on {bind_addr}"))
    })?;

    Ok(RunningServer {
        addr: listening_addr,
        host: advertised_host,
        port: listening_addr.port(),
        fingerprint,
        started_at,
        handle,
        task,
    })
}

pub async fn shutdown_https_server(running: RunningServer) {
    running
        .handle
        .graceful_shutdown(Some(Duration::from_secs(2)));
    let _ = tokio::time::timeout(Duration::from_secs(3), running.task).await;
}
