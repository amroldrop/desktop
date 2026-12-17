use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use tokio::sync::RwLock;

use crate::error::DropLinkError;
use crate::events::EventHub;
use crate::hotspot;
use crate::networking;
use crate::pairing::{PairingManager, PAIRING_TOKEN_TTL_SECS};
use crate::security::{generate_random_hex, AuthVerifier, TlsIdentity};
use crate::server::RunningServer;
use crate::storage::StorageManager;
use crate::transfer::TransferManager;
use crate::types::{
    AppStateSnapshot, ClipboardEntry, LifecycleState, ServerStatus, SharedLinkEntry,
    TrustedDeviceRecord, WebReceiverStatus,
};

pub struct AppState {
    pub events: Arc<EventHub>,
    pub storage: Arc<StorageManager>,
    pub pairing: Arc<PairingManager>,
    pub transfers: Arc<TransferManager>,
    pub(super) lifecycle_state: RwLock<LifecycleState>,
    pub(super) server: RwLock<Option<RunningServer>>,
    pub(super) tls_identity: RwLock<Option<TlsIdentity>>,
    pub(super) last_server_error: RwLock<Option<String>>,
    pub(super) connected_device_id: RwLock<Option<String>>,
    pub(super) ws_connections: RwLock<HashMap<String, Vec<u64>>>,
    pub(super) next_ws_id: AtomicU64,
    pub clipboard: RwLock<Option<ClipboardEntry>>,
    pub shared_links: RwLock<Vec<SharedLinkEntry>>,
    pub web_receiver_pin: RwLock<String>,
}

impl AuthVerifier for Arc<AppState> {
    async fn verify_auth_token(&self, token: &str) -> Option<TrustedDeviceRecord> {
        self.storage.find_by_auth_token(token).await
    }
}

impl AppState {
    pub fn initialize_default() -> Result<Arc<Self>, DropLinkError> {
        let storage = StorageManager::load_default()?;
        let (settings, history) = tokio::task::block_in_place(|| {
            tauri::async_runtime::block_on(async {
                (storage.get_settings().await, storage.get_history().await)
            })
        });
        Ok(Self::from_parts(storage, &settings, history))
    }

    pub async fn initialize_with_storage(storage: StorageManager) -> Arc<Self> {
        let settings = storage.get_settings().await;
        let history = storage.get_history().await;
        Self::from_parts(storage, &settings, history)
    }

    fn from_parts(
        storage: StorageManager,
        settings: &crate::types::AppSettings,
        initial_history: Vec<crate::types::TransferDto>,
    ) -> Arc<Self> {
        let events = Arc::new(EventHub::new());
        let storage = Arc::new(storage);
        let pairing = Arc::new(PairingManager::new(PAIRING_TOKEN_TTL_SECS));
        let transfers = Arc::new(TransferManager::new_with_storage(
            events.clone(),
            settings.max_file_size_bytes,
            PathBuf::from(&settings.destination_dir),
            settings.collision_policy,
            Some(storage.clone()),
            initial_history,
        ));

        Arc::new(Self {
            events,
            storage,
            pairing,
            transfers,
            lifecycle_state: RwLock::new(LifecycleState::Disconnected),
            server: RwLock::new(None),
            tls_identity: RwLock::new(None),
            last_server_error: RwLock::new(None),
            connected_device_id: RwLock::new(None),
            ws_connections: RwLock::new(HashMap::new()),
            next_ws_id: AtomicU64::new(1),
            clipboard: RwLock::new(None),
            shared_links: RwLock::new(Vec::new()),
            web_receiver_pin: RwLock::new(generate_random_hex(4)),
        })
    }

    pub async fn set_lifecycle_state(&self, next: LifecycleState) {
        let mut guard = self.lifecycle_state.write().await;
        if *guard != next {
            *guard = next;
            drop(guard);
            self.events.emit_state_changed(next);
        }
    }

    pub async fn connected_device_id(&self) -> Option<String> {
        self.connected_device_id.read().await.clone()
    }

    pub async fn tls_cert_der(&self) -> Option<Vec<u8>> {
        self.tls_identity
            .read()
            .await
            .as_ref()
            .map(|t| t.cert_der.clone())
    }

    pub async fn server_status(&self) -> ServerStatus {
        let settings = self.storage.get_settings().await;
        let last_error = self.last_server_error.read().await.clone();
        let guard = self.server.read().await;
        match guard.as_ref() {
            Some(running) => ServerStatus {
                running: true,
                host: Some(running.host.clone()),
                port: running.port,
                fingerprint: Some(running.fingerprint.clone()),
                started_at: Some(running.started_at),
                error: None,
            },
            None => ServerStatus {
                running: false,
                host: None,
                port: settings.port,
                fingerprint: None,
                started_at: None,
                error: last_error,
            },
        }
    }

    pub async fn set_transferring_lifecycle(&self) {
        self.set_lifecycle_state(LifecycleState::Transferring).await;
    }

    pub async fn refresh_transfer_lifecycle(&self) {
        if self.transfers.has_active_transfers().await {
            self.set_lifecycle_state(LifecycleState::Transferring).await;
        } else if self.connected_device_id.read().await.is_some() {
            self.set_lifecycle_state(LifecycleState::Connected).await;
        } else if self.server.read().await.is_some() {
            self.set_lifecycle_state(LifecycleState::WaitingForPairing)
                .await;
        } else {
            self.set_lifecycle_state(LifecycleState::Disconnected).await;
        }
    }

    pub async fn get_snapshot(&self) -> AppStateSnapshot {
        let settings = self.storage.get_settings().await;
        let server = self.server_status().await;
        let hotspot_status = hotspot::get_hotspot_status().await;
        let network = networking::run_diagnostics(server.port, server.running);
        let session = self.pairing.current_session_info().await.ok().flatten();
        let connected_id = self.connected_device_id().await;
        let trusted_devices = self
            .storage
            .list_trusted_devices(connected_id.as_deref())
            .await;
        let connected_device = trusted_devices.iter().find(|d| d.is_connected).cloned();
        let transfers = self.transfers.list_dtos().await;
        let lifecycle_state = *self.lifecycle_state.read().await;
        let clipboard = self.clipboard.read().await.clone();
        let shared_links = self.shared_links.read().await.clone();
        let sync_rules = self.storage.list_sync_rules().await;
        let web_receiver = self.web_receiver_status_with(&settings, &server).await;

        AppStateSnapshot {
            lifecycle_state,
            hotspot: hotspot_status,
            network,
            server,
            session,
            connected_device,
            trusted_devices,
            transfers,
            settings,
            clipboard,
            shared_links,
            web_receiver,
            sync_rules,
        }
    }

    pub async fn web_receiver_status_with(
        &self,
        settings: &crate::types::AppSettings,
        server: &ServerStatus,
    ) -> WebReceiverStatus {
        if !settings.web_receiver_enabled {
            return WebReceiverStatus {
                enabled: false,
                url: None,
                pin: None,
            };
        }
        let pin = self.web_receiver_pin.read().await.clone();
        let url = if server.running {
            server
                .host
                .as_ref()
                .map(|h| format!("https://{}:{}/receiver?pin={}", h, server.port, pin))
        } else {
            None
        };
        WebReceiverStatus {
            enabled: true,
            url,
            pin: Some(pin),
        }
    }
}
