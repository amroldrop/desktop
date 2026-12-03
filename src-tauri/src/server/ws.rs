use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use serde::Deserialize;
use tokio::sync::broadcast;

use crate::commands::state::AppState;
use crate::error::DropLinkError;
use crate::security::{extract_bearer_token, AuthVerifier};

#[derive(Debug, Deserialize)]
pub struct WsQuery {
    pub token: Option<String>,
}

/// Upgrades `/api/v1/events` to a WebSocket after validating either
/// `Authorization: Bearer <auth_token>` or `?token=<auth_token>`.
pub async fn ws_events_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, DropLinkError> {
    let token = extract_bearer_token(&headers).or_else(|| {
        query
            .token
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    });

    let token = token.ok_or_else(|| {
        DropLinkError::Unauthorized("Missing WebSocket authentication token".into())
    })?;

    let device = state
        .verify_auth_token(&token)
        .await
        .ok_or_else(|| DropLinkError::Unauthorized("Invalid or revoked auth token".into()))?;

    let conn_id = state.on_ws_connected(&device.device_id).await;

    Ok(ws.on_upgrade(move |socket| handle_ws_socket(socket, state, device.device_id, conn_id)))
}

async fn handle_ws_socket(
    mut socket: WebSocket,
    state: Arc<AppState>,
    device_id: String,
    conn_id: u64,
) {
    let mut rx = state.events.subscribe_ws();

    loop {
        tokio::select! {
            msg = rx.recv() => {
                match msg {
                    Ok(envelope) => {
                        let is_revoked_disconnect = envelope.event == "device_disconnected"
                            && envelope.data.get("device_id").and_then(|v| v.as_str()) == Some(device_id.as_str());

                        if let Ok(json) = serde_json::to_string(&envelope) {
                            if socket.send(Message::Text(json.into())).await.is_err() {
                                break;
                            }
                        }

                        if is_revoked_disconnect {
                            let _ = socket.send(Message::Close(None)).await;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Ping(payload))) => {
                        if socket.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }

    state.on_ws_disconnected(&device_id, conn_id).await;
}
