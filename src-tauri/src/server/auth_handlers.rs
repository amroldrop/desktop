use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::Serialize;

use crate::clipboard;
use crate::commands::state::AppState;
use crate::error::DropLinkError;
use crate::pairing::{PairRequest, PairResponse, ReconnectRequest};
use crate::security::{generate_transfer_id, AuthenticatedDevice};
use crate::types::{now_unix_secs, ApiDeviceInfo, ClipboardEntry, FolderSyncRule, SharedLinkEntry};
use serde::Deserialize;

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
    pub version: u32,
    pub device_name: String,
    pub fingerprint: Option<String>,
    pub timestamp: u64,
    pub capabilities: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct SessionStatusResponse {
    pub session_id: Option<String>,
    pub device_id: String,
    pub device_name: String,
    pub laptop_name: String,
    pub fingerprint: Option<String>,
    pub expires_at: Option<u64>,
    pub paired_at: u64,
    pub last_seen_at: u64,
}

#[derive(Debug, Serialize)]
pub struct DeviceListResponse {
    pub devices: Vec<ApiDeviceInfo>,
}

#[derive(Debug, Serialize)]
pub struct RevokeDeviceResponse {
    pub revoked: bool,
    pub device_id: String,
}

pub async fn health_handler(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    let settings = state.storage.get_settings().await;
    let server = state.server_status().await;

    Json(HealthResponse {
        status: "ok",
        service: "droplink",
        version: 1,
        device_name: settings.device_name,
        fingerprint: server.fingerprint,
        timestamp: now_unix_secs(),
        capabilities: vec![
            "transfer_v1",
            "pause_resume",
            "folder_batch",
            "clipboard_sync",
            "link_share",
            "web_receiver_ready",
        ],
    })
}

pub async fn pair_handler(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PairRequest>,
) -> Result<Json<PairResponse>, DropLinkError> {
    let settings = state.storage.get_settings().await;
    let resp = state
        .pairing
        .pair_device(req, &state.storage, &settings.device_name)
        .await?;

    state.mark_device_connected(&resp.device_id).await?;
    Ok(Json(resp))
}

pub async fn reconnect_handler(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ReconnectRequest>,
) -> Result<Json<PairResponse>, DropLinkError> {
    let settings = state.storage.get_settings().await;
    let resp = state
        .pairing
        .reconnect_device(req, &state.storage, &settings.device_name)
        .await?;

    state.mark_device_connected(&resp.device_id).await?;
    Ok(Json(resp))
}

pub async fn session_handler(
    State(state): State<Arc<AppState>>,
    auth: AuthenticatedDevice,
) -> Result<Json<SessionStatusResponse>, DropLinkError> {
    let now = now_unix_secs();
    let _ = state.storage.touch_device(&auth.device.device_id, now).await;

    let settings = state.storage.get_settings().await;
    let server = state.server_status().await;
    let session = state.pairing.current_session().await;

    Ok(Json(SessionStatusResponse {
        session_id: session.as_ref().map(|s| s.session_id.clone()),
        device_id: auth.device.device_id,
        device_name: auth.device.device_name,
        laptop_name: settings.device_name,
        fingerprint: server.fingerprint,
        expires_at: session.map(|s| s.expires_at),
        paired_at: auth.device.paired_at,
        last_seen_at: now,
    }))
}

pub async fn list_devices_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
) -> Json<DeviceListResponse> {
    let connected = state.connected_device_id().await;
    let devices = state
        .storage
        .list_trusted_devices(connected.as_deref())
        .await
        .iter()
        .map(ApiDeviceInfo::from)
        .collect();
    Json(DeviceListResponse { devices })
}

pub async fn revoke_device_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
) -> Result<Json<RevokeDeviceResponse>, DropLinkError> {
    state.revoke_device(&id).await?;
    Ok(Json(RevokeDeviceResponse {
        revoked: true,
        device_id: id,
    }))
}

#[derive(Debug, Deserialize)]
pub struct ClipboardPostRequest {
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct ClipboardResponse {
    pub enabled: bool,
    pub clipboard: Option<ClipboardEntry>,
}

pub async fn get_clipboard_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
) -> Result<Json<ClipboardResponse>, DropLinkError> {
    let settings = state.storage.get_settings().await;
    if !settings.clipboard_sync_enabled {
        return Err(DropLinkError::Forbidden(
            "Clipboard synchronization is disabled on the Windows host".into(),
        ));
    }
    let current = state.clipboard.read().await.clone();
    Ok(Json(ClipboardResponse {
        enabled: true,
        clipboard: current,
    }))
}

pub async fn post_clipboard_handler(
    State(state): State<Arc<AppState>>,
    auth: AuthenticatedDevice,
    Json(req): Json<ClipboardPostRequest>,
) -> Result<Json<ClipboardResponse>, DropLinkError> {
    let settings = state.storage.get_settings().await;
    if !settings.clipboard_sync_enabled {
        return Err(DropLinkError::Forbidden(
            "Clipboard synchronization is disabled on the Windows host".into(),
        ));
    }
    if req.text.len() > clipboard::MAX_CLIPBOARD_TEXT_BYTES {
        return Err(DropLinkError::PayloadTooLarge(format!(
            "Clipboard text exceeds {} bytes",
            clipboard::MAX_CLIPBOARD_TEXT_BYTES
        )));
    }
    let text_for_win = req.text.clone();
    let _ = tokio::task::spawn_blocking(move || clipboard::write_system_clipboard_text(&text_for_win))
        .await;

    let entry = ClipboardEntry {
        text: req.text,
        source_device: auth.device.device_name,
        updated_at: now_unix_secs(),
    };
    *state.clipboard.write().await = Some(entry.clone());
    state.events.emit_clipboard_updated(&entry);
    Ok(Json(ClipboardResponse {
        enabled: true,
        clipboard: Some(entry),
    }))
}

#[derive(Debug, Deserialize)]
pub struct ShareLinkRequest {
    pub url: String,
    pub title: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LinkListResponse {
    pub links: Vec<SharedLinkEntry>,
}

#[derive(Debug, Serialize)]
pub struct LinkResponse {
    pub link: SharedLinkEntry,
}

pub async fn list_links_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
) -> Json<LinkListResponse> {
    let links = state.shared_links.read().await.clone();
    Json(LinkListResponse { links })
}

pub async fn post_link_handler(
    State(state): State<Arc<AppState>>,
    auth: AuthenticatedDevice,
    Json(req): Json<ShareLinkRequest>,
) -> Result<Json<LinkResponse>, DropLinkError> {
    let trimmed = req.url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) || trimmed.len() > 4096 {
        return Err(DropLinkError::BadRequest(
            "Shared link must be a valid http:// or https:// URL".into(),
        ));
    }
    let entry = SharedLinkEntry {
        link_id: generate_transfer_id(),
        url: trimmed.to_string(),
        title: req.title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()),
        source_device: auth.device.device_name,
        created_at: now_unix_secs(),
    };
    {
        let mut guard = state.shared_links.write().await;
        guard.insert(0, entry.clone());
        if guard.len() > 100 {
            guard.truncate(100);
        }
    }
    state.events.emit_link_shared(&entry);
    Ok(Json(LinkResponse { link: entry }))
}

#[derive(Debug, Serialize)]
pub struct SyncManifestResponse {
    pub rules: Vec<FolderSyncRule>,
}

pub async fn get_sync_manifest_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
) -> Json<SyncManifestResponse> {
    let rules = state.storage.list_sync_rules().await;
    Json(SyncManifestResponse { rules })
}
