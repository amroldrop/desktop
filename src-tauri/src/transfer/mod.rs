pub mod io_helpers;
pub mod streaming;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use futures_util::Stream;
use serde::Deserialize;
use tokio::sync::{RwLock, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::error::DropLinkError;
use crate::events::EventHub;
use crate::security::{generate_transfer_id, sanitize_filename, sanitize_relative_path};
use crate::storage::StorageManager;
use crate::types::{
    now_unix_secs, ApiTransferDirection, CollisionPolicy, DesktopTransferDirection, TransferDto,
    TransferItem, TransferStatus,
};

pub use io_helpers::{
    available_disk_space_bytes, check_disk_space, cleanup_stale_part_files,
    compute_file_sha256_streaming, parse_http_range, unique_destination_path, ByteRange,
};
pub use streaming::{BoxByteStream, PreparedDownload};

const INLINE_DOWNLOAD_HASH_LIMIT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CONCURRENT_TRANSFERS: usize = 3;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CreateTransferRequest {
    pub file_name: String,
    pub file_size: u64,
    pub mime_type: Option<String>,
    pub direction: Option<ApiTransferDirection>,
    pub sha256: Option<String>,
    pub relative_path: Option<String>,
    pub batch_id: Option<String>,
    pub priority: Option<i32>,
    pub rule_id: Option<String>,
}

#[derive(Debug, Clone)]
struct TransferConfig {
    destination_dir: PathBuf,
    max_file_size_bytes: u64,
    collision_policy: CollisionPolicy,
    speed_limit_bytes_per_sec: u64,
}

pub struct TransferRecord {
    pub(super) transfer_id: String,
    pub(super) file_name: String,
    pub(super) relative_path: Option<String>,
    pub(super) batch_id: Option<String>,
    pub(super) file_size: u64,
    pub(super) bytes_transferred: u64,
    pub(super) mime_type: String,
    pub(super) direction: ApiTransferDirection,
    pub(super) status: TransferStatus,
    pub(super) priority: i32,
    pub(super) expected_sha256: Option<String>,
    pub(super) sha256: Option<String>,
    pub(super) sha256_verified: bool,
    pub(super) speed_bytes_per_sec: f64,
    pub(super) average_speed_bytes_per_sec: f64,
    pub(super) eta_seconds: Option<u64>,
    pub(super) supports_range: bool,
    pub(super) local_path: Option<String>,
    pub(super) target_dir_override: Option<PathBuf>,
    pub(super) final_path: Option<PathBuf>,
    pub(super) part_path: Option<PathBuf>,
    pub(super) error_message: Option<String>,
    pub(super) started_at: Option<u64>,
    pub(super) completed_at: Option<u64>,
    pub(super) created_at: u64,
    pub(super) updated_at: u64,
    pub(super) cancel_token: CancellationToken,
    pub(super) pause_requested: Arc<AtomicBool>,
}

impl TransferRecord {
    pub(super) fn to_api_item(&self) -> TransferItem {
        TransferItem {
            transfer_id: self.transfer_id.clone(),
            file_name: self.file_name.clone(),
            relative_path: self.relative_path.clone(),
            batch_id: self.batch_id.clone(),
            file_size: self.file_size,
            bytes_transferred: self.bytes_transferred,
            mime_type: self.mime_type.clone(),
            direction: self.direction,
            status: self.status,
            priority: self.priority,
            sha256: self.sha256.clone().or_else(|| self.expected_sha256.clone()),
            sha256_verified: self.sha256_verified,
            speed_bytes_per_sec: self.speed_bytes_per_sec,
            average_speed_bytes_per_sec: self.average_speed_bytes_per_sec,
            eta_seconds: self.eta_seconds,
            supports_range: self.supports_range,
            error_message: self.error_message.clone(),
            started_at: self.started_at,
            completed_at: self.completed_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    pub(super) fn to_dto(&self) -> TransferDto {
        TransferDto {
            transfer_id: self.transfer_id.clone(),
            file_name: self.file_name.clone(),
            relative_path: self.relative_path.clone(),
            batch_id: self.batch_id.clone(),
            file_size: self.file_size,
            bytes_transferred: self.bytes_transferred,
            mime_type: self.mime_type.clone(),
            direction: DesktopTransferDirection::from(self.direction),
            status: self.status,
            priority: self.priority,
            sha256: self.sha256.clone().or_else(|| self.expected_sha256.clone()),
            sha256_verified: self.sha256_verified,
            speed_bytes_per_sec: self.speed_bytes_per_sec,
            average_speed_bytes_per_sec: self.average_speed_bytes_per_sec,
            eta_seconds: self.eta_seconds,
            supports_range: self.supports_range,
            local_path: self.local_path.clone(),
            error_message: self.error_message.clone(),
            started_at: self.started_at,
            completed_at: self.completed_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    fn from_history_dto(dto: TransferDto) -> Self {
        let direction = match dto.direction {
            DesktopTransferDirection::Receive => ApiTransferDirection::Upload,
            DesktopTransferDirection::Send => ApiTransferDirection::Download,
        };
        let final_path = dto.local_path.as_ref().map(PathBuf::from);
        Self {
            transfer_id: dto.transfer_id,
            file_name: dto.file_name,
            relative_path: dto.relative_path,
            batch_id: dto.batch_id,
            file_size: dto.file_size,
            bytes_transferred: dto.bytes_transferred,
            mime_type: dto.mime_type,
            direction,
            status: dto.status,
            priority: dto.priority,
            expected_sha256: dto.sha256.clone(),
            sha256: dto.sha256,
            sha256_verified: dto.sha256_verified,
            speed_bytes_per_sec: dto.speed_bytes_per_sec,
            average_speed_bytes_per_sec: dto.average_speed_bytes_per_sec,
            eta_seconds: dto.eta_seconds,
            supports_range: dto.supports_range,
            local_path: dto.local_path,
            target_dir_override: None,
            final_path,
            part_path: None,
            error_message: dto.error_message,
            started_at: dto.started_at,
            completed_at: dto.completed_at,
            created_at: dto.created_at,
            updated_at: dto.updated_at,
            cancel_token: CancellationToken::new(),
            pause_requested: Arc::new(AtomicBool::new(false)),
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
    storage: Option<Arc<StorageManager>>,
    concurrency_sem: Arc<Semaphore>,
    store: RwLock<TransferStore>,
}

impl TransferManager {
    pub fn new(events: Arc<EventHub>, max_file_size_bytes: u64, destination_dir: PathBuf) -> Self {
        Self::new_with_storage(events, max_file_size_bytes, destination_dir, CollisionPolicy::Rename, None, Vec::new())
    }

    pub fn new_with_storage(
        events: Arc<EventHub>,
        max_file_size_bytes: u64,
        destination_dir: PathBuf,
        collision_policy: CollisionPolicy,
        storage: Option<Arc<StorageManager>>,
        initial_history: Vec<TransferDto>,
    ) -> Self {
        let mut entries = HashMap::with_capacity(initial_history.len());
        let mut order = Vec::with_capacity(initial_history.len());
        // initial_history is newest-first; store.order is oldest-first
        for dto in initial_history.into_iter().rev() {
            let id = dto.transfer_id.clone();
            let rec = TransferRecord::from_history_dto(dto);
            entries.insert(id.clone(), Arc::new(RwLock::new(rec)));
            order.push(id);
        }

        Self {
            events,
            storage,
            concurrency_sem: Arc::new(Semaphore::new(MAX_CONCURRENT_TRANSFERS)),
            store: RwLock::new(TransferStore {
                config: TransferConfig {
                    destination_dir,
                    max_file_size_bytes,
                    collision_policy,
                    speed_limit_bytes_per_sec: 0,
                },
                entries,
                order,
            }),
        }
    }

    pub async fn update_limits(
        &self,
        destination_dir: PathBuf,
        max_file_size_bytes: u64,
        collision_policy: CollisionPolicy,
    ) {
        let mut guard = self.store.write().await;
        guard.config.destination_dir = destination_dir;
        guard.config.max_file_size_bytes = max_file_size_bytes;
        guard.config.collision_policy = collision_policy;
    }

    pub async fn update_speed_limit_mb_per_sec(&self, mb_per_sec: f64) {
        let bytes = if mb_per_sec.is_finite() && mb_per_sec > 0.0 {
            (mb_per_sec * 1_048_576.0).round() as u64
        } else {
            0
        };
        let mut guard = self.store.write().await;
        guard.config.speed_limit_bytes_per_sec = bytes;
    }

    async fn persist_terminal(&self, dto: &TransferDto) {
        if let Some(ref st) = self.storage {
            st.record_history_entry(dto.clone()).await;
        }
    }

    pub async fn create_api_transfer(
        &self,
        req: CreateTransferRequest,
    ) -> Result<TransferItem, DropLinkError> {
        let clean_name = sanitize_filename(&req.file_name)?;
        let clean_rel = match req.relative_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(rel) => Some(sanitize_relative_path(rel)?.join("/")),
            None => None,
        };
        let expected_sha = io_helpers::normalize_sha256(req.sha256.as_deref())?;
        let direction = req.direction.unwrap_or(ApiTransferDirection::Upload);
        let mime_type = io_helpers::guess_mime_type(&clean_name, req.mime_type.as_deref());

        let (default_dest_dir, max_size, collision_policy) = {
            let guard = self.store.read().await;
            (
                guard.config.destination_dir.clone(),
                guard.config.max_file_size_bytes,
                guard.config.collision_policy,
            )
        };

        let mut target_dir_override: Option<PathBuf> = None;
        if let Some(ref rid) = req.rule_id {
            if let Some(ref st) = self.storage {
                let rule = st.get_sync_rule(rid).await.ok_or_else(|| {
                    DropLinkError::NotFound(format!("Sync rule '{rid}' not found"))
                })?;
                if !rule.enabled || rule.paused {
                    return Err(DropLinkError::Conflict(format!(
                        "Sync rule '{rid}' is paused or disabled"
                    )));
                }
                let p = PathBuf::from(&rule.local_dir);
                std::fs::create_dir_all(&p)?;
                target_dir_override = Some(p);
            }
        }
        let dest_dir = target_dir_override.clone().unwrap_or(default_dest_dir);

        if req.file_size > max_size {
            return Err(DropLinkError::PayloadTooLarge(format!(
                "File size {} exceeds maximum allowed {max_size} bytes",
                req.file_size
            )));
        }

        // Smart duplicate detection: if CollisionPolicy::Skip is enabled and an identical
        // file (matching size and SHA-256) already exists at destination, mark completed immediately.
        if direction == ApiTransferDirection::Upload {
            if matches!(collision_policy, CollisionPolicy::Skip) {
                if let Some(ref exp_sha) = expected_sha {
                    let candidate = match clean_rel.as_deref() {
                        Some(rel) => dest_dir.join(rel),
                        None => dest_dir.join(&clean_name),
                    };
                    if let Ok(meta) = tokio::fs::metadata(&candidate).await {
                        if meta.is_file() && meta.len() == req.file_size {
                            if let Ok(existing_sha) = compute_file_sha256_streaming(&candidate).await {
                                if crate::security::constant_time_eq(&existing_sha, exp_sha) {
                                    let now = now_unix_secs();
                                    let transfer_id = generate_transfer_id();
                                    let record = TransferRecord {
                                        transfer_id: transfer_id.clone(),
                                        file_name: clean_name,
                                        relative_path: clean_rel,
                                        batch_id: req.batch_id,
                                        file_size: req.file_size,
                                        bytes_transferred: req.file_size,
                                        mime_type,
                                        direction,
                                        status: TransferStatus::Completed,
                                        priority: req.priority.unwrap_or(0),
                                        expected_sha256: expected_sha.clone(),
                                        sha256: Some(existing_sha),
                                        sha256_verified: true,
                                        speed_bytes_per_sec: 0.0,
                                        average_speed_bytes_per_sec: 0.0,
                                        eta_seconds: Some(0),
                                        supports_range: true,
                                        local_path: Some(candidate.to_string_lossy().to_string()),
                                        target_dir_override: target_dir_override.clone(),
                                        final_path: Some(candidate),
                                        part_path: None,
                                        error_message: None,
                                        started_at: Some(now),
                                        completed_at: Some(now),
                                        created_at: now,
                                        updated_at: now,
                                        cancel_token: CancellationToken::new(),
                                        pause_requested: Arc::new(AtomicBool::new(false)),
                                    };
                                    let dto = record.to_dto();
                                    let api_item = record.to_api_item();
                                    let arc = Arc::new(RwLock::new(record));
                                    {
                                        let mut guard = self.store.write().await;
                                        guard.entries.insert(transfer_id.clone(), arc);
                                        guard.order.push(transfer_id);
                                    }
                                    self.persist_terminal(&dto).await;
                                    self.events.emit_transfer_updated(&dto, &api_item, Some("transfer_completed"));
                                    return Ok(api_item);
                                }
                            }
                        }
                    }
                }
            }
            check_disk_space(&dest_dir, req.file_size)?;
        }

        let now = now_unix_secs();
        let transfer_id = generate_transfer_id();
        let record = TransferRecord {
            transfer_id: transfer_id.clone(),
            file_name: clean_name,
            relative_path: clean_rel,
            batch_id: req.batch_id,
            file_size: req.file_size,
            bytes_transferred: 0,
            mime_type,
            direction,
            status: TransferStatus::Pending,
            priority: req.priority.unwrap_or(0),
            expected_sha256: expected_sha,
            sha256: None,
            sha256_verified: false,
            speed_bytes_per_sec: 0.0,
            average_speed_bytes_per_sec: 0.0,
            eta_seconds: None,
            supports_range: true,
            local_path: None,
            target_dir_override,
            final_path: None,
            part_path: None,
            error_message: None,
            started_at: None,
            completed_at: None,
            created_at: now,
            updated_at: now,
            cancel_token: CancellationToken::new(),
            pause_requested: Arc::new(AtomicBool::new(false)),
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
        let expanded = tokio::task::spawn_blocking(move || expand_desktop_paths(paths))
            .await
            .map_err(|e| DropLinkError::Internal(format!("Path enumeration failed: {e}")))??;

        let batch_id = if expanded.len() > 1 {
            Some(generate_transfer_id())
        } else {
            None
        };
        let mut created_dtos = Vec::with_capacity(expanded.len());

        for entry in expanded {
            let path = entry.canonical_path;
            let meta = tokio::fs::metadata(&path).await.map_err(|e| {
                DropLinkError::NotFound(format!("Cannot access file '{}': {e}", path.display()))
            })?;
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

            let record = TransferRecord {
                transfer_id: transfer_id.clone(),
                file_name: clean_name,
                relative_path: entry.relative_path,
                batch_id: batch_id.clone(),
                file_size,
                bytes_transferred: 0,
                mime_type,
                direction: ApiTransferDirection::Download,
                status: TransferStatus::Pending,
                priority: 0,
                expected_sha256: None,
                sha256: None,
                sha256_verified: false,
                speed_bytes_per_sec: 0.0,
                average_speed_bytes_per_sec: 0.0,
                eta_seconds: None,
                supports_range: true,
                local_path: Some(path.to_string_lossy().to_string()),
                target_dir_override: None,
                final_path: Some(path.clone()),
                part_path: None,
                error_message: None,
                started_at: None,
                completed_at: None,
                created_at: now,
                updated_at: now,
                cancel_token: CancellationToken::new(),
                pause_requested: Arc::new(AtomicBool::new(false)),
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
                if let Ok(hash) = compute_file_sha256_streaming(&path).await {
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
            self.persist_terminal(&dto).await;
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

    async fn pause_inner(&self, transfer_id: &str) -> Result<(TransferDto, TransferItem), DropLinkError> {
        let rec = self.get_record(transfer_id).await?;
        let (dto, api, already_paused) = {
            let mut guard = rec.write().await;
            if matches!(
                guard.status,
                TransferStatus::Completed | TransferStatus::Cancelled | TransferStatus::Failed
            ) {
                return Err(DropLinkError::Conflict(
                    "Terminal transfer cannot be paused".into(),
                ));
            }
            if guard.status == TransferStatus::Paused {
                (guard.to_dto(), guard.to_api_item(), true)
            } else {
                guard.pause_requested.store(true, Ordering::SeqCst);
                guard.cancel_token.cancel();
                guard.status = TransferStatus::Paused;
                guard.speed_bytes_per_sec = 0.0;
                guard.eta_seconds = None;
                guard.error_message = None;
                guard.updated_at = now_unix_secs();
                (guard.to_dto(), guard.to_api_item(), false)
            }
        };
        if !already_paused {
            self.events
                .emit_transfer_updated(&dto, &api, Some("transfer_paused"));
        }
        Ok((dto, api))
    }

    pub async fn pause_transfer(&self, transfer_id: &str) -> Result<TransferDto, DropLinkError> {
        self.pause_inner(transfer_id).await.map(|(dto, _)| dto)
    }

    pub async fn pause_transfer_api(
        &self,
        transfer_id: &str,
    ) -> Result<TransferItem, DropLinkError> {
        self.pause_inner(transfer_id).await.map(|(_, api)| api)
    }

    async fn resume_inner(&self, transfer_id: &str) -> Result<(TransferDto, TransferItem), DropLinkError> {
        let rec = self.get_record(transfer_id).await?;
        let (dto, api, is_download) = {
            let mut guard = rec.write().await;
            if !matches!(guard.status, TransferStatus::Paused | TransferStatus::Failed) {
                return Err(DropLinkError::Conflict(
                    "Only paused or failed transfers can be resumed".into(),
                ));
            }
            guard.pause_requested.store(false, Ordering::SeqCst);
            guard.cancel_token = CancellationToken::new();
            guard.status = TransferStatus::Pending;
            guard.speed_bytes_per_sec = 0.0;
            guard.eta_seconds = None;
            guard.error_message = None;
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
            Some("transfer_resumed")
        };
        self.events.emit_transfer_updated(&dto, &api, ws_event);
        Ok((dto, api))
    }

    pub async fn resume_transfer(&self, transfer_id: &str) -> Result<TransferDto, DropLinkError> {
        self.resume_inner(transfer_id).await.map(|(dto, _)| dto)
    }

    pub async fn resume_transfer_api(
        &self,
        transfer_id: &str,
    ) -> Result<TransferItem, DropLinkError> {
        self.resume_inner(transfer_id).await.map(|(_, api)| api)
    }

    pub async fn prioritize_transfer(&self, transfer_id: &str) -> Result<TransferDto, DropLinkError> {
        let rec = self.get_record(transfer_id).await?;
        let (dto, api) = {
            let mut guard = rec.write().await;
            guard.priority = guard.priority.saturating_add(1);
            guard.updated_at = now_unix_secs();
            (guard.to_dto(), guard.to_api_item())
        };
        {
            let mut store = self.store.write().await;
            store.order.retain(|id| id != transfer_id);
            store.order.push(transfer_id.to_string());
        }
        self.events.emit_transfer_updated(&dto, &api, None);
        Ok(dto)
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
        if let Some(ref st) = self.storage {
            st.remove_history_entry(transfer_id).await;
        }
        Ok(())
    }

    pub async fn clear_completed(&self) {
        {
            let mut guard = self.store.write().await;
            let store = &mut *guard;
            let mut keep_ids = Vec::with_capacity(store.order.len());
            for id in &store.order {
                if let Some(rec) = store.entries.get(id) {
                    let status = rec.read().await.status;
                    if matches!(
                        status,
                        TransferStatus::Pending | TransferStatus::Transferring | TransferStatus::Paused
                    ) {
                        keep_ids.push(id.clone());
                    } else {
                        store.entries.remove(id);
                    }
                }
            }
            store.order = keep_ids;
        }
        if let Some(ref st) = self.storage {
            st.clear_history().await;
        }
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
        let (default_dest_dir, max_size, collision_policy, speed_limit) = {
            let guard = self.store.read().await;
            (
                guard.config.destination_dir.clone(),
                guard.config.max_file_size_bytes,
                guard.config.collision_policy,
                guard.config.speed_limit_bytes_per_sec,
            )
        };

        let dest_dir = {
            let guard = rec.read().await;
            if guard.direction != ApiTransferDirection::Upload {
                return Err(DropLinkError::BadRequest(
                    "Upload stream is only valid for upload transfers".into(),
                ));
            }
            guard.target_dir_override.clone().unwrap_or(default_dest_dir)
        };

        let _permit = self
            .concurrency_sem
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| DropLinkError::Internal("Transfer queue closed".into()))?;

        let result = streaming::execute_upload_stream(
            rec.clone(),
            self.events.clone(),
            dest_dir,
            max_size,
            collision_policy,
            speed_limit,
            body_stream,
            normalized_sha,
            offset,
        )
        .await;

        let dto = rec.read().await.to_dto();
        if matches!(
            dto.status,
            TransferStatus::Completed | TransferStatus::Failed | TransferStatus::Cancelled
        ) {
            self.persist_terminal(&dto).await;
        }
        result
    }

    pub async fn prepare_download(
        &self,
        transfer_id: &str,
        range_header: Option<&str>,
    ) -> Result<PreparedDownload, DropLinkError> {
        let rec = self.get_record(transfer_id).await?;
        let (file_path, file_name, mime_type, cached_sha, cancel_token, pause_requested) = {
            let guard = rec.read().await;
            if guard.cancel_token.is_cancelled()
                || guard.status == TransferStatus::Cancelled
                || guard.status == TransferStatus::Paused
            {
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
                guard.pause_requested.clone(),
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

        let permit = self
            .concurrency_sem
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| DropLinkError::Internal("Transfer queue closed".into()))?;

        let speed_limit = self.store.read().await.config.speed_limit_bytes_per_sec;
        let content_length = range.map_or(total_size, |r| r.len());
        let stream = streaming::build_download_stream(
            rec.clone(),
            self.events.clone(),
            self.storage.clone(),
            permit,
            file_path,
            range,
            total_size,
            speed_limit,
            cancel_token,
            pause_requested,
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

struct ExpandedDesktopEntry {
    canonical_path: PathBuf,
    relative_path: Option<String>,
}

fn expand_desktop_paths(paths: Vec<String>) -> Result<Vec<ExpandedDesktopEntry>, DropLinkError> {
    let mut out = Vec::new();
    for raw_path in paths {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        let sym_meta = std::fs::symlink_metadata(&path).map_err(|e| {
            DropLinkError::NotFound(format!("Cannot access '{}': {e}", path.display()))
        })?;
        if sym_meta.file_type().is_symlink() {
            return Err(DropLinkError::InvalidFilename(format!(
                "Symlinks are not allowed in transfers: '{}'",
                path.display()
            )));
        }
        if sym_meta.is_file() {
            let canonical = std::fs::canonicalize(&path).unwrap_or(path);
            out.push(ExpandedDesktopEntry {
                canonical_path: canonical,
                relative_path: None,
            });
        } else if sym_meta.is_dir() {
            let root_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| DropLinkError::InvalidFilename("Invalid UTF-8 folder name".into()))?;
            let clean_root = sanitize_filename(root_name)?;
            collect_dir_recursive(&path, &clean_root, 1, &mut out)?;
        } else {
            return Err(DropLinkError::BadRequest(format!(
                "'{}' is not a regular file or directory",
                path.display()
            )));
        }
    }
    Ok(out)
}

fn collect_dir_recursive(
    dir: &Path,
    prefix: &str,
    depth: usize,
    out: &mut Vec<ExpandedDesktopEntry>,
) -> Result<(), DropLinkError> {
    if depth > 16 {
        return Err(DropLinkError::InvalidFilename(
            "Directory nesting exceeds maximum depth (16)".into(),
        ));
    }
    let mut entries: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let p = entry.path();
        let Ok(sym_meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if sym_meta.file_type().is_symlink() {
            continue;
        }
        let Some(name_str) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Ok(clean_seg) = sanitize_filename(name_str) else {
            continue;
        };
        let rel = format!("{prefix}/{clean_seg}");
        if sym_meta.is_file() {
            let canonical = std::fs::canonicalize(&p).unwrap_or(p);
            out.push(ExpandedDesktopEntry {
                canonical_path: canonical,
                relative_path: Some(rel),
            });
        } else if sym_meta.is_dir() {
            collect_dir_recursive(&p, &rel, depth + 1, out)?;
        }
    }
    Ok(())
}
