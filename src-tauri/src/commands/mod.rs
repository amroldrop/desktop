pub mod lifecycle;
pub mod state;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::State;

use crate::hotspot;
use crate::networking;
use crate::types::{
    AppSettings, AppStateSnapshot, HotspotStatus, LifecycleState, NetworkDiagnostics,
    PairingSessionInfo, ServerStatus, TransferDto, TrustedDeviceInfo,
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
        )
        .await;
    Ok(saved)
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
