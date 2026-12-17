use std::sync::RwLock;

use serde::Serialize;
use tauri::Emitter;
use tokio::sync::broadcast;

use crate::types::{
    now_unix_secs, ApiDeviceInfo, ClipboardEntry, FolderSyncRule, HotspotStatus, LifecycleState,
    PairingSessionInfo, SharedLinkEntry, TransferDto, TransferItem, TrustedDeviceInfo,
    WsEventEnvelope,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StateChangedPayload {
    lifecycle_state: LifecycleState,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceDisconnectedUiPayload {
    device_id: String,
    reason: String,
}

#[derive(Debug, Clone, Serialize)]
struct DeviceDisconnectedWsPayload {
    device_id: String,
    reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerErrorPayload {
    code: String,
    message: String,
}

/// Central event dispatcher bridging backend state transitions to both
/// the Tauri desktop WebView (`droplink://*`) and connected mobile WebSocket clients (`/api/v1/events`).
pub struct EventHub {
    ws_tx: broadcast::Sender<WsEventEnvelope>,
    app_handle: RwLock<Option<tauri::AppHandle>>,
}

impl Default for EventHub {
    fn default() -> Self {
        Self::new()
    }
}

impl EventHub {
    pub fn new() -> Self {
        let (ws_tx, _) = broadcast::channel(512);
        Self {
            ws_tx,
            app_handle: RwLock::new(None),
        }
    }

    pub fn attach_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut guard) = self.app_handle.write() {
            *guard = Some(handle);
        }
    }

    pub fn subscribe_ws(&self) -> broadcast::Receiver<WsEventEnvelope> {
        self.ws_tx.subscribe()
    }

    fn emit_tauri<P: Serialize + Clone>(&self, event: &str, payload: P) {
        let handle = self.app_handle.read().ok().and_then(|g| g.clone());
        if let Some(app) = handle {
            let _ = app.emit(event, payload);
        }
    }

    fn emit_ws<D: Serialize>(&self, event: &str, data: D) {
        if let Ok(val) = serde_json::to_value(data) {
            let envelope = WsEventEnvelope {
                event: event.to_string(),
                timestamp: now_unix_secs(),
                data: val,
            };
            let _ = self.ws_tx.send(envelope);
        }
    }

    pub fn emit_state_changed(&self, lifecycle_state: LifecycleState) {
        self.emit_tauri(
            "droplink://state-changed",
            StateChangedPayload { lifecycle_state },
        );
    }

    pub fn emit_hotspot_updated(&self, hotspot: &HotspotStatus) {
        self.emit_tauri("droplink://hotspot-updated", hotspot.clone());
    }

    pub fn emit_session_updated(&self, session: Option<&PairingSessionInfo>) {
        self.emit_tauri("droplink://session-updated", session.cloned());
    }

    pub fn emit_device_connected(&self, device: &TrustedDeviceInfo) {
        self.emit_tauri("droplink://device-connected", device.clone());
        let api_device = ApiDeviceInfo::from(device);
        self.emit_ws("device_connected", api_device);
    }

    pub fn emit_device_disconnected(&self, device_id: &str, reason: &str) {
        self.emit_tauri(
            "droplink://device-disconnected",
            DeviceDisconnectedUiPayload {
                device_id: device_id.to_string(),
                reason: reason.to_string(),
            },
        );
        self.emit_ws(
            "device_disconnected",
            DeviceDisconnectedWsPayload {
                device_id: device_id.to_string(),
                reason: reason.to_string(),
            },
        );
    }

    pub fn emit_transfer_updated(
        &self,
        dto: &TransferDto,
        api_item: &TransferItem,
        ws_event_name: Option<&str>,
    ) {
        self.emit_tauri("droplink://transfer-updated", dto.clone());
        if let Some(ws_name) = ws_event_name {
            self.emit_ws(ws_name, api_item.clone());
        }
    }

    pub fn emit_server_error(&self, code: &str, message: &str) {
        self.emit_tauri(
            "droplink://server-error",
            ServerErrorPayload {
                code: code.to_string(),
                message: message.to_string(),
            },
        );
    }

    pub fn emit_clipboard_updated(&self, entry: &ClipboardEntry) {
        self.emit_tauri("droplink://clipboard-updated", entry.clone());
        self.emit_ws("clipboard_updated", entry.clone());
    }

    pub fn emit_link_shared(&self, entry: &SharedLinkEntry) {
        self.emit_tauri("droplink://link-shared", entry.clone());
        self.emit_ws("link_shared", entry.clone());
    }

    pub fn emit_sync_rules_updated(&self, rules: &[FolderSyncRule]) {
        self.emit_tauri("droplink://sync-rules-updated", rules.to_vec());
        self.emit_ws("sync_rules_updated", serde_json::json!({ "rules": rules }));
    }

    pub fn emit_sync_triggered(&self, rule: &FolderSyncRule) {
        self.emit_tauri("droplink://sync-triggered", rule.clone());
        self.emit_ws("sync_triggered", rule.clone());
    }
}
