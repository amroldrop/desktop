pub mod clipboard;
pub mod commands;
pub mod context_menu;
pub mod error;
pub mod events;
pub mod hotspot;
pub mod networking;
pub mod pairing;
pub mod security;
pub mod server;
pub mod storage;
pub mod sync;
pub mod transfer;
pub mod types;
pub mod web_receiver;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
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
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let state = AppState::initialize_default()
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;

            state.events.attach_app_handle(app.handle().clone());
            app.manage(Arc::clone(&state));

            if let (Ok(show_item), Ok(dropzone_item), Ok(quit_item)) = (
                MenuItem::with_id(app, "show", "Show AmrolDrop", true, None::<&str>),
                MenuItem::with_id(app, "dropzone", "Quick Drop Zone", true, None::<&str>),
                MenuItem::with_id(app, "quit", "Quit AmrolDrop", true, None::<&str>),
            ) {
                if let Ok(menu) = Menu::with_items(app, &[&show_item, &dropzone_item, &quit_item]) {
                    let _ = TrayIconBuilder::new()
                        .menu(&menu)
                        .tooltip("AmrolDrop — Local Wireless Transfer")
                        .on_menu_event(|app_handle, event| match event.id.as_ref() {
                            "show" => {
                                if let Some(win) = app_handle.get_webview_window("main") {
                                    let _ = win.show();
                                    let _ = win.set_focus();
                                }
                            }
                            "dropzone" => {
                                if let Some(win) = app_handle.get_webview_window("dropzone") {
                                    let _ = win.show();
                                    let _ = win.set_focus();
                                } else {
                                    let _ = tauri::WebviewWindowBuilder::new(
                                        app_handle,
                                        "dropzone",
                                        tauri::WebviewUrl::App("index.html#dropzone".into()),
                                    )
                                    .title("AmrolDrop Quick Drop")
                                    .inner_size(300.0, 240.0)
                                    .resizable(false)
                                    .always_on_top(true)
                                    .build();
                                }
                            }
                            "quit" => {
                                app_handle.exit(0);
                            }
                            _ => {}
                        })
                        .build(app);
                }
            }

            let cli_paths = context_menu::parse_send_cli_args(std::env::args());
            let startup_state = Arc::clone(&state);
            tauri::async_runtime::spawn(async move {
                let settings = startup_state.storage.get_settings().await;
                startup_state
                    .transfers
                    .update_speed_limit_mb_per_sec(settings.speed_limit_mb_per_sec)
                    .await;
                if !cli_paths.is_empty() {
                    if let Err(err) = startup_state.transfers.queue_desktop_files(cli_paths).await {
                        tracing::warn!("Failed to queue CLI --send files: {err}");
                    }
                }
                let removed = transfer::cleanup_stale_part_files(
                    PathBuf::from(settings.destination_dir),
                    Duration::from_secs(24 * 3600),
                )
                .await;
                if removed > 0 {
                    tracing::info!("Cleaned up {removed} abandoned .part temporary file(s)");
                }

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
                    let hotspot_creds_changed = current.is_enabled != prev_hotspot.is_enabled
                        || current.ssid != prev_hotspot.ssid
                        || current.passphrase != prev_hotspot.passphrase;
                    if current.state != prev_hotspot.state
                        || current.is_enabled != prev_hotspot.is_enabled
                        || current.client_count != prev_hotspot.client_count
                        || current.ssid != prev_hotspot.ssid
                    {
                        startup_state.events.emit_hotspot_updated(&current);
                        prev_hotspot = current;
                    }
                    if startup_state.connected_device_id().await.is_none() {
                        if hotspot_creds_changed {
                            let _ = startup_state.regenerate_pairing_session().await;
                        } else {
                            let _ = startup_state.refresh_pairing_host_if_changed().await;
                        }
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
            commands::pause_transfer,
            commands::resume_transfer,
            commands::prioritize_transfer,
            commands::retry_transfer,
            commands::remove_transfer,
            commands::clear_completed_transfers,
            commands::get_settings,
            commands::update_settings,
            commands::open_file_location,
            commands::sync_clipboard_to_devices,
            commands::apply_received_clipboard,
            commands::share_link_to_devices,
            commands::regenerate_web_receiver_pin,
            commands::save_sync_rules,
            commands::add_sync_rule,
            commands::toggle_sync_rule,
            commands::remove_sync_rule,
            commands::trigger_sync_rule,
            commands::open_drop_zone,
            commands::export_diagnostics_report,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DropLink Tauri application");
}
