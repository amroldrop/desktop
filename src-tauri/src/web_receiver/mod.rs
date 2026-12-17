use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::commands::state::AppState;
use crate::error::DropLinkError;
use crate::security::{constant_time_eq, extract_bearer_token};
use crate::transfer::CreateTransferRequest;
use crate::types::{ApiTransferDirection, TransferItem};

#[derive(Debug, Deserialize)]
pub struct ReceiverQuery {
    pub pin: Option<String>,
    pub file_name: Option<String>,
    pub file_size: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct WebUploadResponse {
    pub transfer: TransferItem,
}

async fn authorize_web_receiver(
    state: &AppState,
    headers: &HeaderMap,
    query_pin: Option<&str>,
) -> Result<(), DropLinkError> {
    let settings = state.storage.get_settings().await;
    if !settings.web_receiver_enabled {
        return Err(DropLinkError::Forbidden(
            "Web Receiver is disabled in AmrolDrop desktop settings".into(),
        ));
    }

    let provided = extract_bearer_token(headers).or_else(|| {
        headers
            .get("x-receiver-pin")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }).or_else(|| {
        query_pin
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    });

    let token = provided.ok_or_else(|| {
        DropLinkError::Unauthorized("Missing Web Receiver PIN".into())
    })?;

    let expected = state.web_receiver_pin.read().await;
    if !constant_time_eq(&token, &expected) {
        return Err(DropLinkError::Unauthorized("Invalid Web Receiver PIN".into()));
    }
    Ok(())
}

pub async fn receiver_page_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<ReceiverQuery>,
) -> Result<impl IntoResponse, DropLinkError> {
    authorize_web_receiver(&state, &headers, query.pin.as_deref()).await?;

    let html = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>AmrolDrop Web Receiver</title>
<style>
  body { font-family: system-ui, -apple-system, sans-serif; max-width: 560px; margin: 40px auto; padding: 0 20px; background: #0b0e14; color: #f3f1ec; }
  .card { background: #12161f; border: 1px solid #262d3a; border-radius: 14px; padding: 24px; }
  h1 { margin: 0 0 8px; font-size: 20px; }
  p { color: #a2aab8; font-size: 13px; line-height: 1.5; }
  input[type=file] { margin: 16px 0; display: block; width: 100%; }
  button { background: #1a4bff; color: #fff; border: 0; padding: 10px 16px; border-radius: 8px; font-weight: 600; cursor: pointer; }
  #status { margin-top: 14px; font-family: ui-monospace, monospace; font-size: 12px; color: #10b981; }
</style>
</head>
<body>
  <div class="card">
    <h1>AmrolDrop Local Web Receiver</h1>
    <p>Send files directly to Windows over your local HTTPS session. Authenticated by session PIN.</p>
    <input id="fileInput" type="file" multiple />
    <button id="sendBtn" type="button">Send to Windows</button>
    <div id="status">Ready</div>
  </div>
<script>
const params = new URLSearchParams(location.search);
const pin = params.get("pin") || "";
document.getElementById("sendBtn").onclick = async () => {
  const files = document.getElementById("fileInput").files;
  const status = document.getElementById("status");
  if (!files || !files.length) { status.textContent = "Select one or more files first."; return; }
  for (const f of files) {
    status.textContent = "Uploading " + f.name + "...";
    const url = "/receiver/upload?pin=" + encodeURIComponent(pin) + "&file_name=" + encodeURIComponent(f.name) + "&file_size=" + f.size;
    const res = await fetch(url, { method: "POST", body: f, headers: { "Content-Type": "application/octet-stream" } });
    if (!res.ok) { status.textContent = "Failed: " + (await res.text()); return; }
  }
  status.textContent = "All selected files uploaded securely.";
};
</script>
</body>
</html>"#;

    Ok((StatusCode::OK, Html(html)))
}

pub async fn receiver_upload_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<ReceiverQuery>,
    body: Body,
) -> Result<Json<WebUploadResponse>, DropLinkError> {
    authorize_web_receiver(&state, &headers, query.pin.as_deref()).await?;

    let file_name = query
        .file_name
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| DropLinkError::BadRequest("Missing file_name query parameter".into()))?;
    let file_size = query.file_size.unwrap_or(0);

    let created = state
        .transfers
        .create_api_transfer(CreateTransferRequest {
            file_name,
            file_size,
            mime_type: None,
            direction: Some(ApiTransferDirection::Upload),
            sha256: None,
            relative_path: None,
            batch_id: None,
            priority: None,
            rule_id: None,
        })
        .await?;

    state.set_transferring_lifecycle().await;
    let res = state
        .transfers
        .handle_upload_stream(&created.transfer_id, body.into_data_stream(), None, 0)
        .await;
    state.refresh_transfer_lifecycle().await;

    let transfer = res?;
    Ok(Json(WebUploadResponse { transfer }))
}
