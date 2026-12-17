pub mod lifecycle;
pub mod state;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use tauri::{AppHandle, Manager, State};

use crate::clipboard;
use crate::context_menu;
use crate::hotspot;
use crate::networking;
use crate::security::{generate_random_hex, generate_transfer_id};
use crate::types::{
    now_unix_secs, AppSettings, AppStateSnapshot, ClipboardEntry, FolderSyncRule, HotspotStatus,
    LifecycleState, NetworkDiagnostics, PairingSessionInfo, ServerStatus, SharedLinkEntry,
    TransferDto, TrustedDeviceInfo, WebReceiverStatus,
};
use state::AppState;

#[tauri::command]
pub async fn get_app_state(state: State<'_, Arc<AppState>>) -> Result<AppStateSnapshot, String> {
    Ok(state.get_snapshot().await)
}

#[tauri::command]
pub async fn get_hotspot_status(state: State<'_, Arc<AppState>>) -> Result<HotspotStatus, String> {
    let status = hotspot::get_hotspot_status().await;
    state.events.emit_hotspot_updated(&status);
    Ok(status)
}

#[tauri::command]
pub async fn start_hotspot(state: State<'_, Arc<AppState>>) -> Result<HotspotStatus, String> {
    let server_running = state.server_status().await.running;
    if !server_running {
        state
            .set_lifecycle_state(LifecycleState::HotspotStarting)
            .await;
    }

    match hotspot::start_hotspot().await {
        Ok(status) => {
            state.events.emit_hotspot_updated(&status);
            if status.is_enabled {
                // Wait briefly for Windows Wi-Fi Direct virtual adapter IPv4 assignment to come up.
                for _ in 0..8 {
                    let ifaces = networking::discover_interfaces();
                    if ifaces.iter().any(|i| i.is_up && i.is_hotspot_likely) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
            }
            if !server_running && status.is_enabled {
                state
                    .set_lifecycle_state(LifecycleState::HotspotReady)
                    .await;
            } else if server_running && state.connected_device_id().await.is_none() {
                let _ = state.refresh_pairing_host_if_changed().await;
            }
            Ok(status)
        }
        Err(err) => {
            if !server_running {
                state
                    .set_lifecycle_state(LifecycleState::Disconnected)
                    .await;
            }
            Err(err.to_string())
        }
    }
}

#[tauri::command]
pub async fn open_hotspot_settings() -> Result<(), String> {
    hotspot::open_hotspot_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_network_diagnostics(
    state: State<'_, Arc<AppState>>,
) -> Result<NetworkDiagnostics, String> {
    let srv = state.server_status().await;
    if srv.running && state.connected_device_id().await.is_none() {
        let _ = state.refresh_pairing_host_if_changed().await;
    }
    let srv = state.server_status().await;
    Ok(networking::run_diagnostics(srv.port, srv.running))
}

#[tauri::command]
pub async fn allow_firewall_port(
    state: State<'_, Arc<AppState>>,
) -> Result<NetworkDiagnostics, String> {
    let srv = state.server_status().await;
    networking::allow_firewall_port(srv.port).map_err(|e| e.to_string())?;
    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
    Ok(networking::run_diagnostics(srv.port, srv.running))
}

#[tauri::command]
pub async fn start_server(state: State<'_, Arc<AppState>>) -> Result<ServerStatus, String> {
    state
        .inner()
        .start_server()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_server(state: State<'_, Arc<AppState>>) -> Result<ServerStatus, String> {
    Ok(state.stop_server().await)
}

#[tauri::command]
pub async fn regenerate_pairing_session(
    state: State<'_, Arc<AppState>>,
) -> Result<PairingSessionInfo, String> {
    state
        .regenerate_pairing_session()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_trusted_devices(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<TrustedDeviceInfo>, String> {
    let connected = state.connected_device_id().await;
    Ok(state
        .storage
        .list_trusted_devices(connected.as_deref())
        .await)
}

#[tauri::command]
pub async fn revoke_device(
    state: State<'_, Arc<AppState>>,
    device_id: String,
) -> Result<(), String> {
    state
        .revoke_device(&device_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn disconnect_current_device(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.disconnect_current_device().await;
    Ok(())
}

#[tauri::command]
pub async fn queue_files(
    state: State<'_, Arc<AppState>>,
    paths: Vec<String>,
) -> Result<Vec<TransferDto>, String> {
    state
        .transfers
        .queue_desktop_files(paths)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_transfers(state: State<'_, Arc<AppState>>) -> Result<Vec<TransferDto>, String> {
    Ok(state.transfers.list_dtos().await)
}

#[tauri::command]
pub async fn cancel_transfer(
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
) -> Result<TransferDto, String> {
    let dto = state
        .transfers
        .cancel_transfer(&transfer_id)
        .await
        .map_err(|e| e.to_string())?;
    state.refresh_transfer_lifecycle().await;
    Ok(dto)
}

#[tauri::command]
pub async fn retry_transfer(
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
) -> Result<TransferDto, String> {
    state
        .transfers
        .retry_transfer(&transfer_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pause_transfer(
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
) -> Result<TransferDto, String> {
    let dto = state
        .transfers
        .pause_transfer(&transfer_id)
        .await
        .map_err(|e| e.to_string())?;
    state.refresh_transfer_lifecycle().await;
    Ok(dto)
}

#[tauri::command]
pub async fn resume_transfer(
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
) -> Result<TransferDto, String> {
    state
        .transfers
        .resume_transfer(&transfer_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn prioritize_transfer(
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
) -> Result<TransferDto, String> {
    state
        .transfers
        .prioritize_transfer(&transfer_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remove_transfer(
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
) -> Result<(), String> {
    state
        .transfers
        .remove_transfer(&transfer_id)
        .await
        .map_err(|e| e.to_string())?;
    state.refresh_transfer_lifecycle().await;
    Ok(())
}

#[tauri::command]
pub async fn clear_completed_transfers(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.transfers.clear_completed().await;
    Ok(())
}

#[tauri::command]
pub async fn get_settings(state: State<'_, Arc<AppState>>) -> Result<AppSettings, String> {
    Ok(state.storage.get_settings().await)
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, Arc<AppState>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let saved = state
        .storage
        .update_settings(settings)
        .await
        .map_err(|e| e.to_string())?;
    state
        .transfers
        .update_limits(
            PathBuf::from(&saved.destination_dir),
            saved.max_file_size_bytes,
            saved.collision_policy,
        )
        .await;
    state
        .transfers
        .update_speed_limit_mb_per_sec(saved.speed_limit_mb_per_sec)
        .await;
    if let Err(err) = context_menu::set_context_menu_enabled(saved.context_menu_enabled) {
        tracing::warn!("Context menu registration update failed: {err}");
    }
    Ok(saved)
}

#[tauri::command]
pub async fn sync_clipboard_to_devices(
    state: State<'_, Arc<AppState>>,
    text: Option<String>,
    prefer_image: Option<bool>,
) -> Result<ClipboardEntry, String> {
    let settings = state.storage.get_settings().await;
    if !settings.clipboard_sync_enabled {
        return Err("Enable Clipboard Sync in Settings before sharing clipboard content.".to_string());
    }

    let prefer_img = prefer_image.unwrap_or(false);
    let max_img_bytes = settings.clipboard_max_image_bytes.max(64 * 1024) as usize;

    // 1) Try image clipboard first when explicitly requested (and enabled)
    if prefer_img && settings.clipboard_image_sync_enabled && text.is_none() {
        let img = tokio::task::spawn_blocking(move || clipboard::read_system_clipboard_image(max_img_bytes))
            .await
            .map_err(|e| format!("Image clipboard read failed: {e}"))?
            .map_err(|e| e.to_string())?;
        if let Some(png_bytes) = img {
            let byte_size = png_bytes.len() as u64;
            let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
            let entry = ClipboardEntry {
                content_type: "image".to_string(),
                text: String::new(),
                image_base64: Some(b64),
                mime_type: Some("image/png".to_string()),
                byte_size,
                source_device: settings.device_name,
                updated_at: now_unix_secs(),
            };
            *state.clipboard.write().await = Some(entry.clone());
            state.events.emit_clipboard_updated(&entry);
            return Ok(entry);
        }
    }

    // 2) Try explicit text or system text clipboard
    let maybe_text = match text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        Some(t) => Some(t),
        None => tokio::task::spawn_blocking(clipboard::read_system_clipboard_text)
            .await
            .map_err(|e| format!("Clipboard read failed: {e}"))?
            .map_err(|e| e.to_string())?
            .filter(|t| !t.is_empty()),
    };

    if let Some(resolved) = maybe_text {
        if resolved.len() > clipboard::MAX_CLIPBOARD_TEXT_BYTES {
            return Err(format!(
                "Clipboard text exceeds {} bytes",
                clipboard::MAX_CLIPBOARD_TEXT_BYTES
            ));
        }
        let byte_size = resolved.len() as u64;
        let entry = ClipboardEntry {
            content_type: "text".to_string(),
            text: resolved,
            image_base64: None,
            mime_type: Some("text/plain".to_string()),
            byte_size,
            source_device: settings.device_name,
            updated_at: now_unix_secs(),
        };
        *state.clipboard.write().await = Some(entry.clone());
        state.events.emit_clipboard_updated(&entry);
        return Ok(entry);
    }

    // 3) Fallback to image clipboard if enabled
    if settings.clipboard_image_sync_enabled {
        let img = tokio::task::spawn_blocking(move || clipboard::read_system_clipboard_image(max_img_bytes))
            .await
            .map_err(|e| format!("Image clipboard read failed: {e}"))?
            .map_err(|e| e.to_string())?;
        if let Some(png_bytes) = img {
            let byte_size = png_bytes.len() as u64;
            let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
            let entry = ClipboardEntry {
                content_type: "image".to_string(),
                text: String::new(),
                image_base64: Some(b64),
                mime_type: Some("image/png".to_string()),
                byte_size,
                source_device: settings.device_name,
                updated_at: now_unix_secs(),
            };
            *state.clipboard.write().await = Some(entry.clone());
            state.events.emit_clipboard_updated(&entry);
            return Ok(entry);
        }
    }

    Err("Windows clipboard has no text or image to share.".to_string())
}

#[tauri::command]
pub async fn apply_received_clipboard(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let settings = state.storage.get_settings().await;
    if !settings.clipboard_sync_enabled {
        return Err("Clipboard Sync is disabled in Settings.".to_string());
    }
    let entry = state
        .clipboard
        .read()
        .await
        .clone()
        .ok_or_else(|| "No received clipboard content available.".to_string())?;

    if entry.content_type == "image" {
        if !settings.clipboard_image_sync_enabled {
            return Err("Image Clipboard Sync is disabled in Settings.".to_string());
        }
        let b64 = entry
            .image_base64
            .ok_or_else(|| "Received clipboard image payload is empty.".to_string())?;
        let png_bytes = base64::engine::general_purpose::STANDARD
            .decode(&b64)
            .map_err(|e| format!("Invalid clipboard image data: {e}"))?;
        let max_bytes = settings.clipboard_max_image_bytes.max(64 * 1024) as usize;
        tokio::task::spawn_blocking(move || {
            clipboard::write_system_clipboard_image(&png_bytes, max_bytes)
        })
        .await
        .map_err(|e| format!("Image clipboard write failed: {e}"))?
        .map_err(|e| e.to_string())
    } else {
        let text = entry.text;
        tokio::task::spawn_blocking(move || clipboard::write_system_clipboard_text(&text))
            .await
            .map_err(|e| format!("Clipboard write failed: {e}"))?
            .map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn share_link_to_devices(
    state: State<'_, Arc<AppState>>,
    url: String,
    title: Option<String>,
) -> Result<SharedLinkEntry, String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) || trimmed.len() > 4096 {
        return Err("Please enter a valid http:// or https:// URL.".to_string());
    }
    let settings = state.storage.get_settings().await;
    let entry = SharedLinkEntry {
        link_id: generate_transfer_id(),
        url: trimmed.to_string(),
        title: title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()),
        source_device: settings.device_name,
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
    Ok(entry)
}

#[tauri::command]
pub async fn regenerate_web_receiver_pin(
    state: State<'_, Arc<AppState>>,
) -> Result<WebReceiverStatus, String> {
    let next_pin = generate_random_hex(4);
    *state.web_receiver_pin.write().await = next_pin;
    let settings = state.storage.get_settings().await;
    let server = state.server_status().await;
    Ok(state.web_receiver_status_with(&settings, &server).await)
}

#[tauri::command]
pub async fn save_sync_rules(
    state: State<'_, Arc<AppState>>,
    rules: Vec<FolderSyncRule>,
) -> Result<Vec<FolderSyncRule>, String> {
    state
        .storage
        .save_sync_rules(rules.clone())
        .await
        .map_err(|e| e.to_string())?;
    Ok(rules)
}

#[tauri::command]
pub async fn export_diagnostics_report(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    let snapshot = state.get_snapshot().await;
    // Strip any session tokens / web receiver PINs — never include credentials in exported diagnostics.
    let report = serde_json::json!({
        "generatedAt": now_unix_secs(),
        "appVersion": env!("CARGO_PKG_VERSION"),
        "lifecycleState": snapshot.lifecycle_state,
        "hotspot": {
            "state": snapshot.hotspot.state,
            "isAvailable": snapshot.hotspot.is_available,
            "isEnabled": snapshot.hotspot.is_enabled,
            "canStartProgrammatically": snapshot.hotspot.can_start_programmatically,
            "ssid": snapshot.hotspot.ssid,
            "clientCount": snapshot.hotspot.client_count,
            "capabilityStatus": snapshot.hotspot.capability_status,
            "tetheringOperationalState": snapshot.hotspot.tethering_operational_state,
            "message": snapshot.hotspot.message,
        },
        "network": snapshot.network,
        "server": {
            "running": snapshot.server.running,
            "host": snapshot.server.host,
            "port": snapshot.server.port,
            "startedAt": snapshot.server.started_at,
            "error": snapshot.server.error,
        },
        "trustedDeviceCount": snapshot.trusted_devices.len(),
        "transferCount": snapshot.transfers.len(),
        "settings": {
            "port": snapshot.settings.port,
            "maxFileSizeBytes": snapshot.settings.max_file_size_bytes,
            "clipboardSyncEnabled": snapshot.settings.clipboard_sync_enabled,
            "notificationsEnabled": snapshot.settings.notifications_enabled,
            "webReceiverEnabled": snapshot.settings.web_receiver_enabled,
            "collisionPolicy": snapshot.settings.collision_policy,
        }
    });
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_file_location(path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("File path is empty".to_string());
    }
    let target = Path::new(trimmed);
    if !target.exists() {
        return Err(format!("Path does not exist: {trimmed}"));
    }

    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("explorer.exe");
        if target.is_dir() {
            cmd.arg(target.as_os_str());
        } else {
            cmd.arg(format!("/select,{}", target.display()));
        }
        cmd.spawn()
            .map_err(|e| format!("Failed to open Explorer: {e}"))?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Err("Opening file location is only supported on Windows".to_string())
    }
}

#[tauri::command]
pub async fn add_sync_rule(
    state: State<'_, Arc<AppState>>,
    local_dir: String,
    remote_label: String,
    direction: Option<String>,
) -> Result<Vec<FolderSyncRule>, String> {
    let local_trimmed = local_dir.trim().to_string();
    let remote_trimmed = remote_label.trim().to_string();
    if local_trimmed.is_empty() || remote_trimmed.is_empty() {
        return Err("Both local folder and remote folder label are required.".to_string());
    }
    let rule = FolderSyncRule {
        rule_id: generate_transfer_id(),
        local_dir: local_trimmed,
        remote_label: remote_trimmed,
        remote_uri: None,
        direction: direction.unwrap_or_else(|| "android_to_windows".to_string()),
        enabled: true,
        paused: false,
        last_sync_at: None,
        files_synced: 0,
        last_error: None,
    };
    let rules = state
        .storage
        .upsert_sync_rule(rule)
        .await
        .map_err(|e| e.to_string())?;
    state.events.emit_sync_rules_updated(&rules);
    Ok(rules)
}

#[tauri::command]
pub async fn toggle_sync_rule(
    state: State<'_, Arc<AppState>>,
    rule_id: String,
    paused: bool,
) -> Result<Vec<FolderSyncRule>, String> {
    let mut rule = state
        .storage
        .get_sync_rule(&rule_id)
        .await
        .ok_or_else(|| format!("Sync rule '{rule_id}' not found"))?;
    rule.paused = paused;
    let rules = state
        .storage
        .upsert_sync_rule(rule)
        .await
        .map_err(|e| e.to_string())?;
    state.events.emit_sync_rules_updated(&rules);
    Ok(rules)
}

#[tauri::command]
pub async fn remove_sync_rule(
    state: State<'_, Arc<AppState>>,
    rule_id: String,
) -> Result<Vec<FolderSyncRule>, String> {
    let rules = state
        .storage
        .remove_sync_rule(&rule_id)
        .await
        .map_err(|e| e.to_string())?;
    state.events.emit_sync_rules_updated(&rules);
    Ok(rules)
}

#[tauri::command]
pub async fn trigger_sync_rule(
    state: State<'_, Arc<AppState>>,
    rule_id: String,
) -> Result<FolderSyncRule, String> {
    let rule = state
        .storage
        .get_sync_rule(&rule_id)
        .await
        .ok_or_else(|| format!("Sync rule '{rule_id}' not found"))?;
    if !rule.enabled || rule.paused {
        return Err("Resume this sync rule before triggering sync.".to_string());
    }
    state.events.emit_sync_triggered(&rule);
    Ok(rule)
}

#[tauri::command]
pub async fn open_drop_zone(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("dropzone") {
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }
    tauri::WebviewWindowBuilder::new(
        &app,
        "dropzone",
        tauri::WebviewUrl::App("index.html#dropzone".into()),
    )
    .title("AmrolDrop Quick Drop")
    .inner_size(300.0, 240.0)
    .resizable(false)
    .always_on_top(true)
    .build()
    .map_err(|e| format!("Failed to open Quick Drop Zone: {e}"))?;
    Ok(())
}
