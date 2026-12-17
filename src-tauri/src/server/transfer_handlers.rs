use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{
    ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;

use crate::commands::state::AppState;
use crate::error::DropLinkError;
use crate::security::AuthenticatedDevice;
use crate::transfer::CreateTransferRequest;
use crate::types::TransferItem;

#[derive(Debug, Serialize)]
pub struct TransferItemResponse {
    pub transfer: TransferItem,
}

#[derive(Debug, Serialize)]
pub struct TransferListResponse {
    pub transfers: Vec<TransferItem>,
}

#[derive(Debug, Serialize)]
pub struct DeleteTransferResponse {
    pub deleted: bool,
    pub transfer_id: String,
}

pub async fn create_transfer_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Json(req): Json<CreateTransferRequest>,
) -> Result<(StatusCode, Json<TransferItemResponse>), DropLinkError> {
    let transfer = state.transfers.create_api_transfer(req).await?;
    Ok((StatusCode::CREATED, Json(TransferItemResponse { transfer })))
}

pub async fn list_transfers_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
) -> Json<TransferListResponse> {
    let transfers = state.transfers.list_api_items().await;
    Json(TransferListResponse { transfers })
}

pub async fn get_transfer_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
) -> Result<Json<TransferItemResponse>, DropLinkError> {
    let transfer = state.transfers.get_api_item(&id).await?;
    Ok(Json(TransferItemResponse { transfer }))
}

pub async fn delete_transfer_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
) -> Result<Json<DeleteTransferResponse>, DropLinkError> {
    state.transfers.remove_transfer(&id).await?;
    state.refresh_transfer_lifecycle().await;
    Ok(Json(DeleteTransferResponse {
        deleted: true,
        transfer_id: id,
    }))
}

pub async fn cancel_transfer_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
) -> Result<Json<TransferItemResponse>, DropLinkError> {
    let transfer = state.transfers.cancel_transfer_api(&id).await?;
    state.refresh_transfer_lifecycle().await;
    Ok(Json(TransferItemResponse { transfer }))
}

pub async fn retry_transfer_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
) -> Result<Json<TransferItemResponse>, DropLinkError> {
    let transfer = state.transfers.retry_transfer_api(&id).await?;
    Ok(Json(TransferItemResponse { transfer }))
}

pub async fn pause_transfer_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
) -> Result<Json<TransferItemResponse>, DropLinkError> {
    let transfer = state.transfers.pause_transfer_api(&id).await?;
    state.refresh_transfer_lifecycle().await;
    Ok(Json(TransferItemResponse { transfer }))
}

pub async fn resume_transfer_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
) -> Result<Json<TransferItemResponse>, DropLinkError> {
    let transfer = state.transfers.resume_transfer_api(&id).await?;
    Ok(Json(TransferItemResponse { transfer }))
}

pub async fn upload_transfer_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<TransferItemResponse>, DropLinkError> {
    let expected_sha256 = headers
        .get("x-file-sha256")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let offset = match headers.get("x-offset").and_then(|v| v.to_str().ok()) {
        Some(raw) if !raw.trim().is_empty() => raw.trim().parse::<u64>().map_err(|_| {
            DropLinkError::BadRequest(format!("Invalid X-Offset header: '{raw}'"))
        })?,
        _ => 0,
    };

    state.set_transferring_lifecycle().await;
    let result = state
        .transfers
        .handle_upload_stream(&id, body.into_data_stream(), expected_sha256, offset)
        .await;
    state.refresh_transfer_lifecycle().await;

    let transfer = result?;
    Ok(Json(TransferItemResponse { transfer }))
}

pub async fn download_transfer_handler(
    State(state): State<Arc<AppState>>,
    _auth: AuthenticatedDevice,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, DropLinkError> {
    let range_header = headers
        .get(RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let prepared = state
        .transfers
        .prepare_download(&id, range_header.as_deref())
        .await?;

    let status = if prepared.range.is_some() {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };

    let content_range = prepared.content_range_header();
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    resp_headers.insert(
        CONTENT_LENGTH,
        HeaderValue::from_str(&prepared.content_length.to_string())
            .unwrap_or_else(|_| HeaderValue::from_static("0")),
    );

    if let Ok(ct) = HeaderValue::from_str(&prepared.mime_type) {
        resp_headers.insert(CONTENT_TYPE, ct);
    }

    let safe_disp_name = prepared.file_name.replace('"', "_");
    if let Ok(cd) = HeaderValue::from_str(&format!("attachment; filename=\"{safe_disp_name}\"")) {
        resp_headers.insert(CONTENT_DISPOSITION, cd);
    }

    if let Some(cr) = content_range {
        if let Ok(val) = HeaderValue::from_str(&cr) {
            resp_headers.insert(CONTENT_RANGE, val);
        }
    }

    if let Some(sha) = prepared.file_sha256 {
        if let Ok(val) = HeaderValue::from_str(&sha) {
            resp_headers.insert("x-file-sha256", val);
        }
    }

    let body = Body::from_stream(prepared.stream);
    Ok((status, resp_headers, body).into_response())
}
