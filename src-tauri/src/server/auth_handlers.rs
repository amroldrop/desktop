use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use base64::Engine;
use serde::Serialize;

use crate::clipboard;
use crate::commands::state::AppState;
use crate::error::DropLinkError;
use crate::pairing::{PairRequest, PairResponse, ReconnectRequest};
use crate::security::{generate_transfer_id, AuthenticatedDevice};
use crate::sync;
use crate::types::{
    now_unix_secs, ApiDeviceInfo, ClipboardEntry, FolderSyncRule, SharedLinkEntry,
    SyncManifestFileEntry,
};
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
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub image_base64: Option<String>,
    #[serde(default)]
    pub mime_type: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ClipboardResponse {
    pub enabled: bool,
    pub image_enabled: bool,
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
        image_enabled: settings.clipboard_image_sync_enabled,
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

    let content_type = req
        .content_type
        .as_deref()
        .unwrap_or_else(|| if req.image_base64.is_some() { "image" } else { "text" });

    let entry = if content_type == "image" {
        if !settings.clipboard_image_sync_enabled {
            return Err(DropLinkError::Forbidden(
                "Image clipboard synchronization is disabled on the Windows host".into(),
            ));
        }
        let b64 = req
            .image_base64
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DropLinkError::BadRequest("Missing image_base64 payload".into()))?;
        let max_bytes = settings.clipboard_max_image_bytes.max(64 * 1024) as usize;
        // Quick base64 length guard before decoding
        if b64.len() > (max_bytes * 4 / 3) + 64 {
            return Err(DropLinkError::PayloadTooLarge(format!(
                "Clipboard image exceeds maximum {max_bytes} bytes"
            )));
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| DropLinkError::BadRequest(format!("Invalid base64 image: {e}")))?;
        if decoded.len() > max_bytes {
            return Err(DropLinkError::PayloadTooLarge(format!(
                "Clipboard image ({} bytes) exceeds maximum {max_bytes} bytes",
                decoded.len()
            )));
        }
        let byte_size = decoded.len() as u64;
        let mime = req.mime_type.unwrap_or_else(|| "image/png".to_string());
        if mime == "image/png" {
            let png_clone = decoded.clone();
            let _ = tokio::task::spawn_blocking(move || {
                clipboard::write_system_clipboard_image(&png_clone, max_bytes)
            })
            .await;
        }
        ClipboardEntry {
            content_type: "image".to_string(),
            text: String::new(),
            image_base64: Some(b64.to_string()),
            mime_type: Some(mime),
            byte_size,
            source_device: auth.device.device_name,
            updated_at: now_unix_secs(),
        }
    } else {
        let text = req.text.unwrap_or_default();
        if text.len() > clipboard::MAX_CLIPBOARD_TEXT_BYTES {
            return Err(DropLinkError::PayloadTooLarge(format!(
                "Clipboard text exceeds {} bytes",
                clipboard::MAX_CLIPBOARD_TEXT_BYTES
            )));
        }
        let text_for_win = text.clone();
        let _ = tokio::task::spawn_blocking(move || {
            clipboard::write_system_clipboard_text(&text_for_win)
        })
        .await;
        let byte_size = text.len() as u64;
        ClipboardEntry {
            content_type: "text".to_string(),
            text,
            image_base64: None,
            mime_type: Some("text/plain".to_string()),
            byte_size,
            source_device: auth.device.device_name,
            updated_at: now_unix_secs(),
        }
    };

    *state.clipboard.write().await = Some(entry.clone());
    state.events.emit_clipboard_updated(&entry);
    Ok(Json(ClipboardResponse {
        enabled: true,
        image_enabled: settings.clipboard_image_sync_enabled,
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

#[derive(Debug, Deserialize)]
pub struct SyncManifestQuery {
    pub rule_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SyncManifestResponse {
    pub rules: Vec<FolderSyncRule>,
    pub files: Vec<SyncManifestFileEntry>,
}

pub async fn get_sync_manifest_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Query(q): Query<SyncManifestQuery>,
) -> Result<Json<SyncManifestResponse>, DropLinkError> {
    let rules = state.storage.list_sync_rules().await;
    let files = if let Some(ref rid) = q.rule_id {
        let rule = rules
            .iter()
            .find(|r| &r.rule_id == rid)
            .ok_or_else(|| DropLinkError::NotFound(format!("Sync rule '{rid}' not found")))?;
        let dir = std::path::PathBuf::from(&rule.local_dir);
        tokio::task::spawn_blocking(move || sync::scan_local_dir_manifest(&dir))
            .await
            .map_err(|e| DropLinkError::Internal(format!("Manifest scan task failed: {e}")))??
    } else {
        Vec::new()
    };
    Ok(Json(SyncManifestResponse { rules, files }))
}

#[derive(Debug, Deserialize)]
pub struct UpsertSyncRuleRequest {
    pub rule_id: Option<String>,
    pub local_dir: Option<String>,
    pub remote_label: String,
    pub remote_uri: Option<String>,
    pub direction: Option<String>,
    pub enabled: Option<bool>,
    pub paused: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct SyncRulesResponse {
    pub rules: Vec<FolderSyncRule>,
}

pub async fn upsert_sync_rule_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Json(req): Json<UpsertSyncRuleRequest>,
) -> Result<Json<SyncRulesResponse>, DropLinkError> {
    let label = req.remote_label.trim().to_string();
    if label.is_empty() || label.len() > 256 {
        return Err(DropLinkError::BadRequest("Invalid remote_label".into()));
    }
    let settings = state.storage.get_settings().await;
    let local_dir = req
        .local_dir
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| {
            let safe_sub = label
                .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
            std::path::PathBuf::from(&settings.destination_dir)
                .join("Sync")
                .join(safe_sub)
                .to_string_lossy()
                .to_string()
        });

    let rule_id = req.rule_id.unwrap_or_else(generate_transfer_id);
    let existing = state.storage.get_sync_rule(&rule_id).await;
    let rule = FolderSyncRule {
        rule_id,
        local_dir,
        remote_label: label,
        remote_uri: req.remote_uri.or_else(|| existing.as_ref().and_then(|e| e.remote_uri.clone())),
        direction: req.direction.unwrap_or_else(|| "android_to_windows".to_string()),
        enabled: req.enabled.unwrap_or(true),
        paused: req.paused.unwrap_or(false),
        last_sync_at: existing.as_ref().and_then(|e| e.last_sync_at),
        files_synced: existing.as_ref().map(|e| e.files_synced).unwrap_or(0),
        last_error: None,
    };
    let rules = state.storage.upsert_sync_rule(rule).await?;
    state.events.emit_sync_rules_updated(&rules);
    Ok(Json(SyncRulesResponse { rules }))
}

#[derive(Debug, Deserialize)]
pub struct ToggleSyncRuleRequest {
    pub paused: bool,
}

pub async fn toggle_sync_rule_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
    Json(req): Json<ToggleSyncRuleRequest>,
) -> Result<Json<SyncRulesResponse>, DropLinkError> {
    let mut rule = state
        .storage
        .get_sync_rule(&id)
        .await
        .ok_or_else(|| DropLinkError::NotFound(format!("Sync rule '{id}' not found")))?;
    rule.paused = req.paused;
    let rules = state.storage.upsert_sync_rule(rule).await?;
    state.events.emit_sync_rules_updated(&rules);
    Ok(Json(SyncRulesResponse { rules }))
}

pub async fn delete_sync_rule_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
) -> Result<Json<SyncRulesResponse>, DropLinkError> {
    let rules = state.storage.remove_sync_rule(&id).await?;
    state.events.emit_sync_rules_updated(&rules);
    Ok(Json(SyncRulesResponse { rules }))
}

pub async fn trigger_sync_rule_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
) -> Result<Json<FolderSyncRule>, DropLinkError> {
    let rule = state
        .storage
        .get_sync_rule(&id)
        .await
        .ok_or_else(|| DropLinkError::NotFound(format!("Sync rule '{id}' not found")))?;
    if !rule.enabled || rule.paused {
        return Err(DropLinkError::Conflict("Sync rule is paused or disabled".into()));
    }
    state.events.emit_sync_triggered(&rule);
    Ok(Json(rule))
}

#[derive(Debug, Deserialize)]
pub struct CompleteSyncRuleRequest {
    pub files_synced: u64,
    pub error: Option<String>,
}

pub async fn complete_sync_rule_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
    Json(req): Json<CompleteSyncRuleRequest>,
) -> Result<Json<SyncRulesResponse>, DropLinkError> {
    let mut rule = state
        .storage
        .get_sync_rule(&id)
        .await
        .ok_or_else(|| DropLinkError::NotFound(format!("Sync rule '{id}' not found")))?;
    rule.last_sync_at = Some(now_unix_secs());
    rule.files_synced = rule.files_synced.saturating_add(req.files_synced);
    rule.last_error = req.error;
    let rules = state.storage.upsert_sync_rule(rule).await?;
    state.events.emit_sync_rules_updated(&rules);
    Ok(Json(SyncRulesResponse { rules }))
}
