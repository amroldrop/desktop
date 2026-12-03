pub mod commands;
pub mod error;
pub mod events;
pub mod hotspot;
pub mod networking;
pub mod pairing;
pub mod security;
pub mod server;
pub mod storage;
pub mod transfer;
pub mod types;

use std::sync::Arc;

use tauri::Manager;
use tracing_subscriber::EnvFilter;

pub use commands::state::AppState;

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .try_init();

    security::ensure_crypto_provider();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let state = AppState::initialize_default()
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;

            state.events.attach_app_handle(app.handle().clone());
            app.manage(Arc::clone(&state));

            let startup_state = Arc::clone(&state);
            tauri::async_runtime::spawn(async move {
                let mut prev_hotspot = hotspot::get_hotspot_status().await;
                startup_state.events.emit_hotspot_updated(&prev_hotspot);

                if let Err(err) = startup_state.start_server().await {
                    tracing::warn!("Initial HTTPS server auto-start failed: {err}");
                }

                // Adaptive watcher: poll every 3s while unpaired so external Hotspot changes
                // update the QR IP quickly, and back off to 12s once connected to save CPU.
                loop {
                    let is_unpaired = startup_state.connected_device_id().await.is_none();
                    let delay = if is_unpaired {
                        std::time::Duration::from_secs(3)
                    } else {
                        std::time::Duration::from_secs(12)
                    };
                    tokio::time::sleep(delay).await;

                    let current = hotspot::get_hotspot_status().await;
                    if current.state != prev_hotspot.state
                        || current.is_enabled != prev_hotspot.is_enabled
                        || current.client_count != prev_hotspot.client_count
                        || current.ssid != prev_hotspot.ssid
                    {
                        startup_state.events.emit_hotspot_updated(&current);
                        prev_hotspot = current;
                    }
                    if startup_state.connected_device_id().await.is_none() {
                        let _ = startup_state.refresh_pairing_host_if_changed().await;
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::get_hotspot_status,
            commands::start_hotspot,
            commands::open_hotspot_settings,
            commands::get_network_diagnostics,
            commands::allow_firewall_port,
            commands::start_server,
            commands::stop_server,
            commands::regenerate_pairing_session,
            commands::get_trusted_devices,
            commands::revoke_device,
            commands::disconnect_current_device,
            commands::queue_files,
            commands::get_transfers,
            commands::cancel_transfer,
            commands::retry_transfer,
            commands::remove_transfer,
            commands::clear_completed_transfers,
            commands::get_settings,
            commands::update_settings,
            commands::open_file_location,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DropLink Tauri application");
}
