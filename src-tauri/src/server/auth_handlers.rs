use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::Serialize;

use crate::commands::state::AppState;
use crate::error::DropLinkError;
use crate::pairing::{PairRequest, PairResponse, ReconnectRequest};
use crate::security::AuthenticatedDevice;
use crate::types::{now_unix_secs, ApiDeviceInfo};

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
    pub version: u32,
    pub device_name: String,
    pub fingerprint: Option<String>,
    pub timestamp: u64,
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
