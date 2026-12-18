use std::sync::Arc;

use base64::Engine;
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::error::DropLinkError;
use crate::security::{
    constant_time_eq, generate_auth_token, generate_pairing_token, generate_reconnect_secret,
    generate_session_id,
};
use crate::storage::StorageManager;
use crate::types::{now_unix_secs, PairingSessionInfo, QrPayload, TrustedDeviceRecord};

pub const PAIRING_TOKEN_TTL_SECS: u64 = 300; // 5 minutes

#[derive(Debug, Clone)]
pub struct ActivePairingSession {
    pub session_id: String,
    pub token: String,
    pub token_used: bool,
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
    pub device_name: String,
    pub expires_at: u64,
    pub ssid: Option<String>,
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PairRequest {
    pub session_id: String,
    pub token: String,
    pub device_id: String,
    pub device_name: String,
    pub platform: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairResponse {
    pub device_id: String,
    pub session_id: String,
    pub auth_token: String,
    pub reconnect_secret: String,
    pub laptop_name: String,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReconnectRequest {
    pub device_id: String,
    pub reconnect_secret: String,
    pub device_name: Option<String>,
}

pub struct PairingManager {
    session: RwLock<Option<ActivePairingSession>>,
    ttl_secs: u64,
}

impl PairingManager {
    pub fn new(ttl_secs: u64) -> Self {
        Self {
            session: RwLock::new(None),
            ttl_secs,
        }
    }

    pub async fn create_session(
        &self,
        host: String,
        port: u16,
        fingerprint: String,
        device_name: String,
        ssid: Option<String>,
        passphrase: Option<String>,
    ) -> Result<PairingSessionInfo, DropLinkError> {
        let now = now_unix_secs();
        let session = ActivePairingSession {
            session_id: generate_session_id(),
            token: generate_pairing_token(),
            token_used: false,
            host,
            port,
            fingerprint,
            device_name,
            expires_at: now + self.ttl_secs,
            ssid,
            passphrase,
        };

        let info = build_pairing_session_info(&session)?;
        *self.session.write().await = Some(session);
        Ok(info)
    }

    pub async fn current_session_info(&self) -> Result<Option<PairingSessionInfo>, DropLinkError> {
        let guard = self.session.read().await;
        match guard.as_ref() {
            Some(s) => Ok(Some(build_pairing_session_info(s)?)),
            None => Ok(None),
        }
    }

    pub async fn current_session(&self) -> Option<ActivePairingSession> {
        self.session.read().await.clone()
    }

    pub async fn clear_session(&self) {
        *self.session.write().await = None;
    }

    /// Validates a pairing request against the active session, marks the short-lived pairing token
    /// as consumed, issues `auth_token` + `reconnect_secret`, and persists the trusted device.
    pub async fn pair_device(
        &self,
        req: PairRequest,
        storage: &Arc<StorageManager>,
        laptop_name: &str,
    ) -> Result<PairResponse, DropLinkError> {
        if req.device_id.trim().is_empty() || req.device_name.trim().is_empty() {
            return Err(DropLinkError::BadRequest(
                "device_id and device_name are required".into(),
            ));
        }

        let now = now_unix_secs();
        let session_id = {
            let mut guard = self.session.write().await;
            let active = guard.as_mut().ok_or_else(|| {
                DropLinkError::Conflict("No active pairing session on server".into())
            })?;

            if now > active.expires_at {
                return Err(DropLinkError::PairingExpired(
                    "Pairing QR code has expired. Regenerate a new QR code on Windows.".into(),
                ));
            }

            if !constant_time_eq(&active.session_id, req.session_id.trim())
                || !constant_time_eq(&active.token, req.token.trim())
            {
                return Err(DropLinkError::Unauthorized(
                    "Invalid pairing session_id or token".into(),
                ));
            }

            if active.token_used {
                return Err(DropLinkError::Conflict(
                    "Pairing token has already been used. Regenerate QR code to pair another device."
                        .into(),
                ));
            }

            active.token_used = true;
            active.session_id.clone()
        };

        let auth_token = generate_auth_token();
        let reconnect_secret = generate_reconnect_secret();
        let platform = req
            .platform
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "android".to_string());

        let record = TrustedDeviceRecord {
            device_id: req.device_id.trim().to_string(),
            device_name: req.device_name.trim().to_string(),
            platform,
            auth_token: auth_token.clone(),
            reconnect_secret: reconnect_secret.clone(),
            paired_at: now,
            last_seen_at: now,
        };

        storage.upsert_trusted_device(record).await?;

        Ok(PairResponse {
            device_id: req.device_id.trim().to_string(),
            session_id,
            auth_token,
            reconnect_secret,
            laptop_name: laptop_name.to_string(),
            expires_at: now + 86_400,
        })
    }

    /// Re-authenticates a previously trusted device using its stored `reconnect_secret`,
    /// rotating its `auth_token` without needing to re-scan the QR code.
    pub async fn reconnect_device(
        &self,
        req: ReconnectRequest,
        storage: &Arc<StorageManager>,
        laptop_name: &str,
    ) -> Result<PairResponse, DropLinkError> {
        let existing = storage
            .get_device(req.device_id.trim())
            .await
            .ok_or_else(|| {
                DropLinkError::Unauthorized(
                    "Device is unknown or has been revoked on Windows".into(),
                )
            })?;

        if !constant_time_eq(&existing.reconnect_secret, req.reconnect_secret.trim()) {
            return Err(DropLinkError::Unauthorized(
                "Invalid reconnect secret".into(),
            ));
        }

        let now = now_unix_secs();
        let new_auth_token = generate_auth_token();
        let new_reconnect_secret = generate_reconnect_secret();

        let session_id = {
            let guard = self.session.read().await;
            guard
                .as_ref()
                .map(|s| s.session_id.clone())
                .unwrap_or_else(generate_session_id)
        };

        let updated = TrustedDeviceRecord {
            device_id: existing.device_id.clone(),
            device_name: req
                .device_name
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or(existing.device_name),
            platform: existing.platform,
            auth_token: new_auth_token.clone(),
            reconnect_secret: new_reconnect_secret.clone(),
            paired_at: existing.paired_at,
            last_seen_at: now,
        };

        storage.upsert_trusted_device(updated.clone()).await?;

        Ok(PairResponse {
            device_id: updated.device_id,
            session_id,
            auth_token: new_auth_token,
            reconnect_secret: new_reconnect_secret,
            laptop_name: laptop_name.to_string(),
            expires_at: now + 86_400,
        })
    }
}

pub fn generate_qr_svg(payload_json: &str) -> Result<(String, String), DropLinkError> {
    let code = QrCode::new(payload_json.as_bytes())
        .map_err(|e| DropLinkError::Internal(format!("QR code generation failed: {e}")))?;

    let svg_str = code
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .dark_color(svg::Color("#0f172a"))
        .light_color(svg::Color("#ffffff"))
        .build();

    let encoded = base64::engine::general_purpose::STANDARD.encode(svg_str.as_bytes());
    let data_uri = format!("data:image/svg+xml;base64,{encoded}");
    Ok((svg_str, data_uri))
}

pub fn build_pairing_session_info(
    session: &ActivePairingSession,
) -> Result<PairingSessionInfo, DropLinkError> {
    let payload = QrPayload {
        version: 1,
        host: session.host.clone(),
        port: session.port,
        session_id: session.session_id.clone(),
        token: session.token.clone(),
        fingerprint: session.fingerprint.clone(),
        device_name: session.device_name.clone(),
        expires_at: session.expires_at,
        ssid: session.ssid.clone(),
        passphrase: session.passphrase.clone(),
    };

    let qr_payload_json = serde_json::to_string(&payload)?;
    let (qr_svg, qr_svg_data_uri) = generate_qr_svg(&qr_payload_json)?;

    Ok(PairingSessionInfo {
        session_id: session.session_id.clone(),
        token: session.token.clone(),
        host: session.host.clone(),
        port: session.port,
        fingerprint: session.fingerprint.clone(),
        device_name: session.device_name.clone(),
        expires_at: session.expires_at,
        qr_payload_json,
        qr_svg,
        qr_svg_data_uri,
    })
}
