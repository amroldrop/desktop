pub mod io_helpers;
pub mod streaming;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use futures_util::Stream;
use serde::Deserialize;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

use crate::error::DropLinkError;
use crate::events::EventHub;
use crate::security::{generate_transfer_id, sanitize_filename};
use crate::types::{
    now_unix_secs, ApiTransferDirection, DesktopTransferDirection, TransferDto, TransferItem,
    TransferStatus,
};

pub use io_helpers::{
    available_disk_space_bytes, check_disk_space, compute_file_sha256_streaming, parse_http_range,
    unique_destination_path, ByteRange,
};
pub use streaming::{BoxByteStream, PreparedDownload};

const INLINE_DOWNLOAD_HASH_LIMIT_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTransferRequest {
    pub file_name: String,
    pub file_size: u64,
    pub mime_type: Option<String>,
    pub direction: Option<ApiTransferDirection>,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone)]
struct TransferConfig {
    destination_dir: PathBuf,
    max_file_size_bytes: u64,
}

pub struct TransferRecord {
    pub(super) transfer_id: String,
    pub(super) file_name: String,
    pub(super) file_size: u64,
    pub(super) bytes_transferred: u64,
    pub(super) mime_type: String,
    pub(super) direction: ApiTransferDirection,
    pub(super) status: TransferStatus,
    pub(super) expected_sha256: Option<String>,
    pub(super) sha256: Option<String>,
    pub(super) sha256_verified: bool,
    pub(super) speed_bytes_per_sec: f64,
    pub(super) eta_seconds: Option<u64>,
    pub(super) supports_range: bool,
    pub(super) local_path: Option<String>,
    pub(super) final_path: Option<PathBuf>,
    pub(super) part_path: Option<PathBuf>,
    pub(super) error_message: Option<String>,
    pub(super) created_at: u64,
    pub(super) updated_at: u64,
    pub(super) cancel_token: CancellationToken,
}

impl TransferRecord {
    pub(super) fn to_api_item(&self) -> TransferItem {
        TransferItem {
            transfer_id: self.transfer_id.clone(),
            file_name: self.file_name.clone(),
            file_size: self.file_size,
            bytes_transferred: self.bytes_transferred,
            mime_type: self.mime_type.clone(),
            direction: self.direction,
            status: self.status,
            sha256: self.sha256.clone().or_else(|| self.expected_sha256.clone()),
            sha256_verified: self.sha256_verified,
            speed_bytes_per_sec: self.speed_bytes_per_sec,
            eta_seconds: self.eta_seconds,
            supports_range: self.supports_range,
            error_message: self.error_message.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    pub(super) fn to_dto(&self) -> TransferDto {
        TransferDto {
            transfer_id: self.transfer_id.clone(),
            file_name: self.file_name.clone(),
            file_size: self.file_size,
            bytes_transferred: self.bytes_transferred,
            mime_type: self.mime_type.clone(),
            direction: DesktopTransferDirection::from(self.direction),
            status: self.status,
            sha256: self.sha256.clone().or_else(|| self.expected_sha256.clone()),
            sha256_verified: self.sha256_verified,
            speed_bytes_per_sec: self.speed_bytes_per_sec,
            eta_seconds: self.eta_seconds,
            supports_range: self.supports_range,
            local_path: self.local_path.clone(),
            error_message: self.error_message.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

struct TransferStore {
    config: TransferConfig,
    entries: HashMap<String, Arc<RwLock<TransferRecord>>>,
    order: Vec<String>,
}

pub struct TransferManager {
    events: Arc<EventHub>,
    store: RwLock<TransferStore>,
}

impl TransferManager {
    pub fn new(events: Arc<EventHub>, max_file_size_bytes: u64, destination_dir: PathBuf) -> Self {
        Self {
            events,
            store: RwLock::new(TransferStore {
                config: TransferConfig {
                    destination_dir,
                    max_file_size_bytes,
                },
                entries: HashMap::new(),
                order: Vec::new(),
            }),
        }
    }

    pub async fn update_limits(&self, destination_dir: PathBuf, max_file_size_bytes: u64) {
        let mut guard = self.store.write().await;
        guard.config.destination_dir = destination_dir;
        guard.config.max_file_size_bytes = max_file_size_bytes;
    }

    pub async fn create_api_transfer(
        &self,
        req: CreateTransferRequest,
    ) -> Result<TransferItem, DropLinkError> {
        let clean_name = sanitize_filename(&req.file_name)?;
        let expected_sha = io_helpers::normalize_sha256(req.sha256.as_deref())?;
        let direction = req.direction.unwrap_or(ApiTransferDirection::Upload);
        let mime_type = io_helpers::guess_mime_type(&clean_name, req.mime_type.as_deref());

        let (dest_dir, max_size) = {
            let guard = self.store.read().await;
            (
                guard.config.destination_dir.clone(),
                guard.config.max_file_size_bytes,
            )
        };

        if req.file_size > max_size {
            return Err(DropLinkError::PayloadTooLarge(format!(
                "File size {} exceeds maximum allowed {max_size} bytes",
                req.file_size
            )));
        }
        if direction == ApiTransferDirection::Upload {
            check_disk_space(&dest_dir, req.file_size)?;
        }

        let now = now_unix_secs();
        let transfer_id = generate_transfer_id();
        let record = TransferRecord {
            transfer_id: transfer_id.clone(),
            file_name: clean_name,
            file_size: req.file_size,
            bytes_transferred: 0,
            mime_type,
            direction,
            status: TransferStatus::Pending,
            expected_sha256: expected_sha,
            sha256: None,
            sha256_verified: false,
            speed_bytes_per_sec: 0.0,
            eta_seconds: None,
            supports_range: true,
            local_path: None,
            final_path: None,
            part_path: None,
            error_message: None,
            created_at: now,
            updated_at: now,
            cancel_token: CancellationToken::new(),
        };

        let dto = record.to_dto();
        let api_item = record.to_api_item();
        let arc = Arc::new(RwLock::new(record));

        {
            let mut guard = self.store.write().await;
            guard.entries.insert(transfer_id.clone(), arc);
            guard.order.push(transfer_id);
        }

        self.events.emit_transfer_updated(&dto, &api_item, None);
        Ok(api_item)
    }

    pub async fn queue_desktop_files(
        &self,
        paths: Vec<String>,
    ) -> Result<Vec<TransferDto>, DropLinkError> {
        let max_size = self.store.read().await.config.max_file_size_bytes;
        let mut created_dtos = Vec::with_capacity(paths.len());

        for raw_path in paths {
            let trimmed = raw_path.trim();
            if trimmed.is_empty() {
                continue;
            }
            let path = PathBuf::from(trimmed);
            let meta = tokio::fs::metadata(&path).await.map_err(|e| {
                DropLinkError::NotFound(format!("Cannot access file '{}': {e}", path.display()))
            })?;
            if !meta.is_file() {
                return Err(DropLinkError::BadRequest(format!(
                    "'{}' is not a regular file",
                    path.display()
                )));
            }
            let file_size = meta.len();
            if file_size > max_size {
                return Err(DropLinkError::PayloadTooLarge(format!(
                    "File '{}' ({file_size} bytes) exceeds max allowed {max_size} bytes",
                    path.display()
                )));
            }

            let raw_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| DropLinkError::InvalidFilename("Invalid UTF-8 file name".into()))?;
            let clean_name = sanitize_filename(raw_name)?;
            let mime_type = io_helpers::guess_mime_type(&clean_name, None);
            let now = now_unix_secs();
            let transfer_id = generate_transfer_id();
            let canonical_path = std::fs::canonicalize(&path).unwrap_or(path);

            let record = TransferRecord {
                transfer_id: transfer_id.clone(),
                file_name: clean_name,
                file_size,
                bytes_transferred: 0,
                mime_type,
                direction: ApiTransferDirection::Download,
                status: TransferStatus::Pending,
                expected_sha256: None,
                sha256: None,
                sha256_verified: false,
                speed_bytes_per_sec: 0.0,
                eta_seconds: None,
                supports_range: true,
                local_path: Some(canonical_path.to_string_lossy().to_string()),
                final_path: Some(canonical_path.clone()),
                part_path: None,
                error_message: None,
                created_at: now,
                updated_at: now,
                cancel_token: CancellationToken::new(),
            };

            let dto = record.to_dto();
            let api_item = record.to_api_item();
            let arc = Arc::new(RwLock::new(record));

            {
                let mut guard = self.store.write().await;
                guard.entries.insert(transfer_id.clone(), arc.clone());
                guard.order.push(transfer_id);
            }

            self.events
                .emit_transfer_updated(&dto, &api_item, Some("transfer_started"));
            created_dtos.push(dto);

            // Precompute SHA-256 asynchronously so multi-GB files never block queueing.
            tokio::spawn(async move {
                if let Ok(hash) = compute_file_sha256_streaming(&canonical_path).await {
                    let mut guard = arc.write().await;
                    if guard.sha256.is_none() {
                        guard.sha256 = Some(hash);
                    }
                }
            });
        }

        Ok(created_dtos)
    }

    async fn ordered_records(&self) -> Vec<Arc<RwLock<TransferRecord>>> {
        let guard = self.store.read().await;
        guard
            .order
            .iter()
            .rev()
            .filter_map(|id| guard.entries.get(id).cloned())
            .collect()
    }

    async fn get_record(&self, transfer_id: &str) -> Result<Arc<RwLock<TransferRecord>>, DropLinkError> {
        self.store
            .read()
            .await
            .entries
            .get(transfer_id)
            .cloned()
            .ok_or_else(|| DropLinkError::NotFound(format!("Transfer '{transfer_id}' not found")))
    }

    pub async fn list_dtos(&self) -> Vec<TransferDto> {
        let records = self.ordered_records().await;
        let mut out = Vec::with_capacity(records.len());
        for rec in records {
            out.push(rec.read().await.to_dto());
        }
        out
    }

    pub async fn list_api_items(&self) -> Vec<TransferItem> {
        let records = self.ordered_records().await;
        let mut out = Vec::with_capacity(records.len());
        for rec in records {
            out.push(rec.read().await.to_api_item());
        }
        out
    }

    pub async fn get_dto(&self, transfer_id: &str) -> Result<TransferDto, DropLinkError> {
        let rec = self.get_record(transfer_id).await?;
        let dto = rec.read().await.to_dto();
        Ok(dto)
    }

    pub async fn get_api_item(&self, transfer_id: &str) -> Result<TransferItem, DropLinkError> {
        let rec = self.get_record(transfer_id).await?;
        let item = rec.read().await.to_api_item();
        Ok(item)
    }

    pub async fn has_active_transfers(&self) -> bool {
        let records = self.ordered_records().await;
        for rec in records {
            if rec.read().await.status == TransferStatus::Transferring {
                return true;
            }
        }
        false
    }

    async fn cancel_inner(&self, transfer_id: &str) -> Result<(TransferDto, TransferItem), DropLinkError> {
        let rec = self.get_record(transfer_id).await?;
        let (dto, api, part_to_remove, already_cancelled) = {
            let mut guard = rec.write().await;
            if guard.status == TransferStatus::Completed {
                return Err(DropLinkError::Conflict(
                    "Completed transfer cannot be cancelled".into(),
                ));
            }
            if guard.status == TransferStatus::Cancelled {
                (guard.to_dto(), guard.to_api_item(), None, true)
            } else {
                guard.cancel_token.cancel();
                guard.status = TransferStatus::Cancelled;
                guard.speed_bytes_per_sec = 0.0;
                guard.eta_seconds = None;
                guard.error_message = Some("Cancelled by user".into());
                guard.updated_at = now_unix_secs();
                (
                    guard.to_dto(),
                    guard.to_api_item(),
                    guard.part_path.clone(),
                    false,
                )
            }
        };

        if let Some(part) = part_to_remove {
            let _ = tokio::fs::remove_file(part).await;
        }
        if !already_cancelled {
            self.events
                .emit_transfer_updated(&dto, &api, Some("transfer_cancelled"));
        }
        Ok((dto, api))
    }

    pub async fn cancel_transfer(&self, transfer_id: &str) -> Result<TransferDto, DropLinkError> {
        self.cancel_inner(transfer_id).await.map(|(dto, _)| dto)
    }

    pub async fn cancel_transfer_api(
        &self,
        transfer_id: &str,
    ) -> Result<TransferItem, DropLinkError> {
        self.cancel_inner(transfer_id).await.map(|(_, api)| api)
    }

    async fn retry_inner(&self, transfer_id: &str) -> Result<(TransferDto, TransferItem), DropLinkError> {
        let rec = self.get_record(transfer_id).await?;
        let (part_to_remove, source_to_check) = {
            let guard = rec.read().await;
            if !matches!(guard.status, TransferStatus::Failed | TransferStatus::Cancelled) {
                return Err(DropLinkError::Conflict(
                    "Only failed or cancelled transfers can be retried".into(),
                ));
            }
            let src = if guard.direction == ApiTransferDirection::Download {
                guard.final_path.clone()
            } else {
                None
            };
            (guard.part_path.clone(), src)
        };

        if let Some(src) = source_to_check {
            if !tokio::fs::try_exists(&src).await.unwrap_or(false) {
                return Err(DropLinkError::NotFound(format!(
                    "Source file '{}' no longer exists",
                    src.display()
                )));
            }
        }
        if let Some(part) = part_to_remove {
            let _ = tokio::fs::remove_file(part).await;
        }

        let (dto, api, is_download) = {
            let mut guard = rec.write().await;
            guard.status = TransferStatus::Pending;
            guard.bytes_transferred = 0;
            guard.speed_bytes_per_sec = 0.0;
            guard.eta_seconds = None;
            guard.error_message = None;
            guard.sha256_verified = false;
            guard.cancel_token = CancellationToken::new();
            if guard.direction == ApiTransferDirection::Upload {
                guard.part_path = None;
                guard.final_path = None;
                guard.local_path = None;
            }
            guard.updated_at = now_unix_secs();
            (
                guard.to_dto(),
                guard.to_api_item(),
                guard.direction == ApiTransferDirection::Download,
            )
        };

        let ws_event = if is_download {
            Some("transfer_started")
        } else {
            None
        };
        self.events.emit_transfer_updated(&dto, &api, ws_event);
        Ok((dto, api))
    }

    pub async fn retry_transfer(&self, transfer_id: &str) -> Result<TransferDto, DropLinkError> {
        self.retry_inner(transfer_id).await.map(|(dto, _)| dto)
    }

    pub async fn retry_transfer_api(
        &self,
        transfer_id: &str,
    ) -> Result<TransferItem, DropLinkError> {
        self.retry_inner(transfer_id).await.map(|(_, api)| api)
    }

    pub async fn remove_transfer(&self, transfer_id: &str) -> Result<(), DropLinkError> {
        let rec = {
            let mut guard = self.store.write().await;
            let rec = guard.entries.remove(transfer_id).ok_or_else(|| {
                DropLinkError::NotFound(format!("Transfer '{transfer_id}' not found"))
            })?;
            guard.order.retain(|id| id != transfer_id);
            rec
        };

        let part_to_remove = {
            let guard = rec.read().await;
            if matches!(
                guard.status,
                TransferStatus::Pending | TransferStatus::Transferring
            ) {
                guard.cancel_token.cancel();
            }
            guard.part_path.clone()
        };

        if let Some(part) = part_to_remove {
            let _ = tokio::fs::remove_file(part).await;
        }
        Ok(())
    }

    pub async fn clear_completed(&self) {
        let mut guard = self.store.write().await;
        let store = &mut *guard;
        let mut keep_ids = Vec::with_capacity(store.order.len());
        for id in &store.order {
            if let Some(rec) = store.entries.get(id) {
                let status = rec.read().await.status;
                if matches!(status, TransferStatus::Pending | TransferStatus::Transferring) {
                    keep_ids.push(id.clone());
                } else {
                    store.entries.remove(id);
                }
            }
        }
        store.order = keep_ids;
    }

    pub async fn handle_upload_stream<S, B, E>(
        &self,
        transfer_id: &str,
        body_stream: S,
        expected_sha256: Option<String>,
        offset: u64,
    ) -> Result<TransferItem, DropLinkError>
    where
        S: Stream<Item = Result<B, E>> + Send,
        B: AsRef<[u8]> + Send,
        E: std::fmt::Display + Send,
    {
        let rec = self.get_record(transfer_id).await?;
        let normalized_sha = io_helpers::normalize_sha256(expected_sha256.as_deref())?;
        let (dest_dir, max_size) = {
            let guard = self.store.read().await;
            (
                guard.config.destination_dir.clone(),
                guard.config.max_file_size_bytes,
            )
        };

        {
            let guard = rec.read().await;
            if guard.direction != ApiTransferDirection::Upload {
                return Err(DropLinkError::BadRequest(
                    "Upload stream is only valid for upload transfers".into(),
                ));
            }
        }

        streaming::execute_upload_stream(
            rec,
            self.events.clone(),
            dest_dir,
            max_size,
            body_stream,
            normalized_sha,
            offset,
        )
        .await
    }

    pub async fn prepare_download(
        &self,
        transfer_id: &str,
        range_header: Option<&str>,
    ) -> Result<PreparedDownload, DropLinkError> {
        let rec = self.get_record(transfer_id).await?;
        let (file_path, file_name, mime_type, cached_sha, cancel_token) = {
            let guard = rec.read().await;
            if guard.cancel_token.is_cancelled() || guard.status == TransferStatus::Cancelled {
                return Err(DropLinkError::Cancelled);
            }
            if guard.direction != ApiTransferDirection::Download
                && guard.status != TransferStatus::Completed
            {
                return Err(DropLinkError::Conflict(
                    "File is not available for download".into(),
                ));
            }
            let path = guard.final_path.clone().ok_or_else(|| {
                DropLinkError::NotFound("Transfer has no associated local file".into())
            })?;
            (
                path,
                guard.file_name.clone(),
                guard.mime_type.clone(),
                guard.sha256.clone(),
                guard.cancel_token.clone(),
            )
        };

        let meta = tokio::fs::metadata(&file_path).await.map_err(|e| {
            DropLinkError::NotFound(format!("Local file '{}' not found: {e}", file_path.display()))
        })?;
        let total_size = meta.len();

        let range = match range_header.map(str::trim).filter(|s| !s.is_empty()) {
            Some(hdr) => Some(parse_http_range(hdr, total_size)?),
            None => None,
        };

        let file_sha256 = match cached_sha {
            Some(sha) => Some(sha),
            None if total_size <= INLINE_DOWNLOAD_HASH_LIMIT_BYTES => {
                if let Ok(hash) = compute_file_sha256_streaming(&file_path).await {
                    rec.write().await.sha256 = Some(hash.clone());
                    Some(hash)
                } else {
                    None
                }
            }
            None => None,
        };

        let content_length = range.map_or(total_size, |r| r.len());
        let stream = streaming::build_download_stream(
            rec.clone(),
            self.events.clone(),
            file_path,
            range,
            total_size,
            cancel_token,
        )
        .await?;

        let transfer = rec.read().await.to_api_item();
        Ok(PreparedDownload {
            transfer,
            file_name,
            mime_type,
            total_size,
            range,
            content_length,
            file_sha256,
            stream,
        })
    }
}
