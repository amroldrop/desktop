use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::error::DropLinkError;
use crate::networking;
use crate::security::TlsIdentity;
use crate::server::{shutdown_https_server, spawn_https_server};
use crate::types::{
    now_unix_secs, LifecycleState, PairingSessionInfo, ServerStatus, TrustedDeviceInfo,
};

use super::state::AppState;

impl AppState {
    pub async fn start_server(self: &Arc<Self>) -> Result<ServerStatus, DropLinkError> {
        let settings = self.storage.get_settings().await;
        self.start_server_with_bind(IpAddr::V4(Ipv4Addr::UNSPECIFIED), settings.port)
            .await
    }

    pub async fn start_server_with_bind(
        self: &Arc<Self>,
        bind_ip: IpAddr,
        port: u16,
    ) -> Result<ServerStatus, DropLinkError> {
        if self.server.read().await.is_some() {
            return Ok(self.server_status().await);
        }

        self.set_lifecycle_state(LifecycleState::ServerStarting).await;
        let settings = self.storage.get_settings().await;
        let interfaces = networking::discover_interfaces();
        let host = if bind_ip.is_loopback() {
            "127.0.0.1".to_string()
        } else {
            networking::select_best_host(&interfaces).unwrap_or_else(|| "127.0.0.1".to_string())
        };

        let mut san_hosts: Vec<String> = interfaces
            .iter()
            .filter(|i| i.is_up)
            .map(|i| i.ipv4.clone())
            .collect();
        if !san_hosts.contains(&host) {
            san_hosts.push(host.clone());
        }

        let tls = TlsIdentity::generate(&san_hosts)?;
        let started_at = now_unix_secs();

        let running = match spawn_https_server(
            self.clone(),
            bind_ip,
            port,
            host.clone(),
            tls.clone(),
            started_at,
        )
        .await
        {
            Ok(srv) => srv,
            Err(err) => {
                *self.last_server_error.write().await = Some(err.to_string());
                self.events
                    .emit_server_error(err.code(), &err.to_string());
                self.set_lifecycle_state(LifecycleState::Disconnected).await;
                return Err(err);
            }
        };

        let actual_port = running.port;
        let fingerprint = running.fingerprint.clone();
        *self.last_server_error.write().await = None;
        *self.tls_identity.write().await = Some(tls);
        *self.server.write().await = Some(running);

        let hs = crate::hotspot::get_hotspot_status().await;
        let (ssid, passphrase) = if hs.is_enabled {
            (hs.ssid, hs.passphrase)
        } else {
            (None, None)
        };

        let session = self
            .pairing
            .create_session(host, actual_port, fingerprint, settings.device_name, ssid, passphrase)
            .await?;
        self.events.emit_session_updated(Some(&session));

        let next_state = if self.connected_device_id.read().await.is_some() {
            LifecycleState::Connected
        } else {
            LifecycleState::WaitingForPairing
        };
        self.set_lifecycle_state(next_state).await;

        Ok(self.server_status().await)
    }

    pub async fn stop_server(&self) -> ServerStatus {
        let running = self.server.write().await.take();
        if let Some(srv) = running {
            shutdown_https_server(srv).await;
        }
        *self.tls_identity.write().await = None;
        self.pairing.clear_session().await;
        self.events.emit_session_updated(None);

        if let Some(device_id) = self.connected_device_id.write().await.take() {
            self.ws_connections.write().await.remove(&device_id);
            self.events
                .emit_device_disconnected(&device_id, "server_stopped");
        }

        self.set_lifecycle_state(LifecycleState::Disconnected).await;
        self.server_status().await
    }

    pub async fn regenerate_pairing_session(&self) -> Result<PairingSessionInfo, DropLinkError> {
        let srv = self.server_status().await;
        if !srv.running {
            return Err(DropLinkError::Conflict(
                "Start the HTTPS server before generating a pairing session".into(),
            ));
        }

        let settings = self.storage.get_settings().await;
        let interfaces = networking::discover_interfaces();
        let host = networking::select_best_host(&interfaces)
            .or(srv.host.clone())
            .unwrap_or_else(|| "127.0.0.1".to_string());

        // Keep RunningServer.host aligned when Hotspot / Wi-Fi interface changes after startup.
        if let Some(running) = self.server.write().await.as_mut() {
            running.host = host.clone();
        }

        let fingerprint = srv
            .fingerprint
            .ok_or_else(|| DropLinkError::Internal("Missing server TLS fingerprint".into()))?;

        let hs = crate::hotspot::get_hotspot_status().await;
        let (ssid, passphrase) = if hs.is_enabled {
            (hs.ssid, hs.passphrase)
        } else {
            (None, None)
        };

        let session = self
            .pairing
            .create_session(host, srv.port, fingerprint, settings.device_name, ssid, passphrase)
            .await?;
        self.events.emit_session_updated(Some(&session));

        if self.connected_device_id.read().await.is_none() {
            self.set_lifecycle_state(LifecycleState::WaitingForPairing)
                .await;
        }
        Ok(session)
    }

    /// Refreshes the active pairing session if the best local host IPv4 (e.g. newly activated
    /// Windows Mobile Hotspot adapter) changed while no device is currently connected.
    pub async fn refresh_pairing_host_if_changed(&self) -> Result<bool, DropLinkError> {
        let srv = self.server_status().await;
        if !srv.running || self.connected_device_id.read().await.is_some() {
            return Ok(false);
        }
        let interfaces = networking::discover_interfaces();
        let Some(best_host) = networking::select_best_host(&interfaces) else {
            return Ok(false);
        };
        if srv.host.as_deref() == Some(best_host.as_str()) {
            return Ok(false);
        }
        let _ = self.regenerate_pairing_session().await?;
        Ok(true)
    }

    pub async fn mark_device_connected(&self, device_id: &str) -> Result<(), DropLinkError> {
        let record = self.storage.get_device(device_id).await.ok_or_else(|| {
            DropLinkError::NotFound(format!("Trusted device '{device_id}' not found"))
        })?;

        *self.connected_device_id.write().await = Some(device_id.to_string());

        let info = TrustedDeviceInfo {
            device_id: record.device_id,
            device_name: record.device_name,
            platform: record.platform,
            paired_at: record.paired_at,
            last_seen_at: record.last_seen_at,
            is_connected: true,
        };
        self.events.emit_device_connected(&info);

        if self.transfers.has_active_transfers().await {
            self.set_lifecycle_state(LifecycleState::Transferring).await;
        } else {
            self.set_lifecycle_state(LifecycleState::Connected).await;
        }
        Ok(())
    }

    pub async fn on_ws_connected(&self, device_id: &str) -> u64 {
        let conn_id = self.next_ws_id.fetch_add(1, Ordering::Relaxed);
        self.ws_connections
            .write()
            .await
            .entry(device_id.to_string())
            .or_default()
            .push(conn_id);

        let already_connected = self.connected_device_id.read().await.as_deref() == Some(device_id);
        if !already_connected {
            let _ = self.mark_device_connected(device_id).await;
        }
        conn_id
    }

    pub async fn on_ws_disconnected(&self, device_id: &str, conn_id: u64) {
        let no_remaining = {
            let mut guard = self.ws_connections.write().await;
            if let Some(list) = guard.get_mut(device_id) {
                list.retain(|&id| id != conn_id);
                if list.is_empty() {
                    guard.remove(device_id);
                    true
                } else {
                    false
                }
            } else {
                true
            }
        };

        if no_remaining {
            let mut connected = self.connected_device_id.write().await;
            if connected.as_deref() == Some(device_id) {
                *connected = None;
                drop(connected);
                self.events
                    .emit_device_disconnected(device_id, "connection_closed");
                let next = if self.server.read().await.is_some() {
                    LifecycleState::ConnectionLost
                } else {
                    LifecycleState::Disconnected
                };
                self.set_lifecycle_state(next).await;
            }
        }
    }

    pub async fn disconnect_current_device(&self) {
        let prev = self.connected_device_id.write().await.take();
        if let Some(device_id) = prev {
            self.ws_connections.write().await.remove(&device_id);
            self.events
                .emit_device_disconnected(&device_id, "disconnected_by_host");
            let next = if self.server.read().await.is_some() {
                LifecycleState::WaitingForPairing
            } else {
                LifecycleState::Disconnected
            };
            self.set_lifecycle_state(next).await;
        }
    }

    pub async fn revoke_device(&self, device_id: &str) -> Result<(), DropLinkError> {
        let removed = self.storage.remove_trusted_device(device_id).await?;
        if !removed {
            return Err(DropLinkError::NotFound(format!(
                "Trusted device '{device_id}' not found"
            )));
        }

        self.ws_connections.write().await.remove(device_id);
        let was_connected = {
            let mut guard = self.connected_device_id.write().await;
            if guard.as_deref() == Some(device_id) {
                *guard = None;
                true
            } else {
                false
            }
        };

        if was_connected {
            self.events.emit_device_disconnected(device_id, "revoked");
            let next = if self.server.read().await.is_some() {
                LifecycleState::WaitingForPairing
            } else {
                LifecycleState::Disconnected
            };
            self.set_lifecycle_state(next).await;
        }
        Ok(())
    }
}
