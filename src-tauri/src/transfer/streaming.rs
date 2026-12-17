use std::io::SeekFrom;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Bytes;
use bytes::BytesMut;
use futures_util::{stream, Stream, StreamExt};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufWriter};
use tokio::sync::{OwnedSemaphorePermit, RwLock};
use tokio_util::sync::CancellationToken;

use crate::error::DropLinkError;
use crate::events::EventHub;
use crate::security::{allocate_unique_paths_in_subdir, constant_time_eq, Sha256Hasher};
use crate::storage::StorageManager;
use crate::types::{now_unix_secs, CollisionPolicy, TransferItem, TransferStatus};

use super::io_helpers::{
    check_disk_space, compute_file_sha256_streaming, unique_destination_path, ByteRange,
    STREAM_CHUNK_SIZE,
};
use super::TransferRecord;

const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(200);

pub type BoxByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>;

pub struct PreparedDownload {
    pub transfer: TransferItem,
    pub file_name: String,
    pub mime_type: String,
    pub total_size: u64,
    pub range: Option<ByteRange>,
    pub content_length: u64,
    pub file_sha256: Option<String>,
    pub stream: BoxByteStream,
}

impl PreparedDownload {
    pub fn content_range_header(&self) -> Option<String> {
        self.range
            .map(|r| format!("bytes {}-{}/{}", r.start, r.end, self.total_size))
    }
}

struct ProgressTracker {
    started_at: Instant,
    last_emit_at: Instant,
    initial_offset: u64,
    total_size: u64,
}

impl ProgressTracker {
    fn new(initial_offset: u64, total_size: u64) -> Self {
        let now = Instant::now();
        Self {
            started_at: now,
            last_emit_at: now - PROGRESS_EMIT_INTERVAL,
            initial_offset,
            total_size,
        }
    }

    fn metrics(&self, bytes_transferred: u64) -> (f64, Option<u64>) {
        let elapsed = self.started_at.elapsed().as_secs_f64();
        let delta = bytes_transferred.saturating_sub(self.initial_offset);
        let speed = if elapsed >= 0.02 {
            delta as f64 / elapsed
        } else {
            0.0
        };
        let eta = if bytes_transferred >= self.total_size && self.total_size > 0 {
            Some(0)
        } else if speed > 1.0 && self.total_size > bytes_transferred {
            let remaining = (self.total_size - bytes_transferred) as f64;
            Some((remaining / speed).ceil() as u64)
        } else {
            None
        };
        (speed, eta)
    }

    fn should_emit(&mut self) -> bool {
        if self.last_emit_at.elapsed() >= PROGRESS_EMIT_INTERVAL {
            self.last_emit_at = Instant::now();
            true
        } else {
            false
        }
    }
}

async fn fail_record(
    record: &Arc<RwLock<TransferRecord>>,
    events: &EventHub,
    message: String,
) {
    let (dto, api) = {
        let mut guard = record.write().await;
        if guard.status == TransferStatus::Cancelled {
            return;
        }
        guard.status = TransferStatus::Failed;
        guard.speed_bytes_per_sec = 0.0;
        guard.eta_seconds = None;
        guard.error_message = Some(message);
        guard.updated_at = now_unix_secs();
        (guard.to_dto(), guard.to_api_item())
    };
    events.emit_transfer_updated(&dto, &api, Some("transfer_failed"));
}

async fn cancel_record(record: &Arc<RwLock<TransferRecord>>, events: &EventHub) {
    let (dto, api) = {
        let mut guard = record.write().await;
        let was_cancelled = guard.status == TransferStatus::Cancelled;
        guard.status = TransferStatus::Cancelled;
        guard.speed_bytes_per_sec = 0.0;
        guard.eta_seconds = None;
        if guard.error_message.is_none() {
            guard.error_message = Some("Cancelled by user".into());
        }
        guard.updated_at = now_unix_secs();
        if was_cancelled {
            return;
        }
        (guard.to_dto(), guard.to_api_item())
    };
    events.emit_transfer_updated(&dto, &api, Some("transfer_cancelled"));
}

async fn pause_record(
    record: &Arc<RwLock<TransferRecord>>,
    events: &EventHub,
    bytes_transferred: u64,
) {
    let (dto, api) = {
        let mut guard = record.write().await;
        let was_paused = guard.status == TransferStatus::Paused;
        guard.status = TransferStatus::Paused;
        guard.bytes_transferred = bytes_transferred;
        guard.speed_bytes_per_sec = 0.0;
        guard.eta_seconds = None;
        guard.error_message = None;
        guard.updated_at = now_unix_secs();
        if was_paused {
            return;
        }
        (guard.to_dto(), guard.to_api_item())
    };
    events.emit_transfer_updated(&dto, &api, Some("transfer_paused"));
}

pub struct BandwidthThrottle {
    limit_bytes_per_sec: u64,
    window_start: Instant,
    bytes_in_window: u64,
}

impl BandwidthThrottle {
    pub fn new(limit_bytes_per_sec: u64) -> Self {
        Self {
            limit_bytes_per_sec,
            window_start: Instant::now(),
            bytes_in_window: 0,
        }
    }

    pub async fn consume(&mut self, bytes: usize) {
        if self.limit_bytes_per_sec == 0 || bytes == 0 {
            return;
        }
        self.bytes_in_window = self.bytes_in_window.saturating_add(bytes as u64);
        let expected_secs = self.bytes_in_window as f64 / self.limit_bytes_per_sec as f64;
        let elapsed = self.window_start.elapsed().as_secs_f64();
        if expected_secs > elapsed {
            let sleep_dur = Duration::from_secs_f64((expected_secs - elapsed).min(2.0));
            tokio::time::sleep(sleep_dur).await;
        }
        if self.window_start.elapsed() >= Duration::from_secs(1) {
            self.window_start = Instant::now();
            self.bytes_in_window = 0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_upload_stream<S, B, E>(
    record: Arc<RwLock<TransferRecord>>,
    events: Arc<EventHub>,
    dest_dir: PathBuf,
    max_file_size_bytes: u64,
    collision_policy: CollisionPolicy,
    speed_limit_bytes_per_sec: u64,
    body_stream: S,
    expected_sha256: Option<String>,
    offset: u64,
) -> Result<TransferItem, DropLinkError>
where
    S: Stream<Item = Result<B, E>> + Send,
    B: AsRef<[u8]> + Send,
    E: std::fmt::Display + Send,
{
    let (raw_name, rel_path, declared_size, cancel_token, pause_requested, existing_part, existing_final) = {
        let guard = record.read().await;
        if guard.cancel_token.is_cancelled() || guard.status == TransferStatus::Cancelled {
            return Err(DropLinkError::Cancelled);
        }
        if guard.status == TransferStatus::Completed {
            return Err(DropLinkError::Conflict("Transfer is already completed".into()));
        }
        if offset == 0 && guard.status != TransferStatus::Pending {
            return Err(DropLinkError::Conflict(
                "Transfer cannot start from offset 0 in its current state".into(),
            ));
        }
        (
            guard.file_name.clone(),
            guard.relative_path.clone(),
            guard.file_size,
            guard.cancel_token.clone(),
            guard.pause_requested.clone(),
            guard.part_path.clone(),
            guard.final_path.clone(),
        )
    };

    if declared_size > max_file_size_bytes {
        return Err(DropLinkError::PayloadTooLarge(format!(
            "File size {declared_size} exceeds maximum allowed {max_file_size_bytes} bytes"
        )));
    }
    if offset > declared_size {
        return Err(DropLinkError::RangeNotSatisfiable(format!(
            "Upload offset {offset} exceeds declared file size {declared_size}"
        )));
    }

    let (final_path, part_path, unique_name) = if offset == 0 {
        check_disk_space(&dest_dir, declared_size)?;
        allocate_unique_paths_in_subdir(&dest_dir, &raw_name, rel_path.as_deref(), collision_policy)?
    } else {
        let p = existing_part.ok_or_else(|| {
            DropLinkError::Conflict("No partial upload exists to resume from X-Offset".into())
        })?;
        let f = existing_final.ok_or_else(|| {
            DropLinkError::Conflict("Missing destination path for resumed upload".into())
        })?;
        let meta = tokio::fs::metadata(&p).await.map_err(|_| {
            DropLinkError::Conflict("Partial upload file no longer exists".into())
        })?;
        if meta.len() < offset {
            return Err(DropLinkError::RangeNotSatisfiable(format!(
                "Partial file length {} is smaller than requested X-Offset {offset}",
                meta.len()
            )));
        }
        (f, p, raw_name)
    };

    let file = if offset == 0 {
        tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part_path)
            .await?
    } else {
        let mut f = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&part_path)
            .await?;
        f.set_len(offset).await?;
        f.seek(SeekFrom::Start(offset)).await?;
        f
    };

    {
        let (dto, api) = {
            let mut guard = record.write().await;
            guard.file_name = unique_name;
            guard.final_path = Some(final_path.clone());
            guard.part_path = Some(part_path.clone());
            guard.status = TransferStatus::Transferring;
            guard.bytes_transferred = offset;
            guard.speed_bytes_per_sec = 0.0;
            guard.eta_seconds = None;
            guard.error_message = None;
            if let Some(ref exp) = expected_sha256 {
                guard.expected_sha256 = Some(exp.clone());
            }
            if guard.started_at.is_none() {
                guard.started_at = Some(now_unix_secs());
            }
            guard.updated_at = now_unix_secs();
            (guard.to_dto(), guard.to_api_item())
        };
        events.emit_transfer_updated(&dto, &api, Some("transfer_started"));
    }

    let mut writer = BufWriter::with_capacity(STREAM_CHUNK_SIZE, file);
    let mut hasher = if offset == 0 { Some(Sha256Hasher::new()) } else { None };
    let mut total_written = offset;
    let mut tracker = ProgressTracker::new(offset, declared_size);
    let mut throttle = BandwidthThrottle::new(speed_limit_bytes_per_sec);

    tokio::pin!(body_stream);

    loop {
        let next_item = tokio::select! {
            biased;
            _ = cancel_token.cancelled() => {
                if pause_requested.load(Ordering::SeqCst) {
                    let _ = writer.flush().await;
                    drop(writer);
                    pause_record(&record, &events, total_written).await;
                    return Err(DropLinkError::Conflict("Transfer paused".into()));
                }
                drop(writer);
                let _ = tokio::fs::remove_file(&part_path).await;
                cancel_record(&record, &events).await;
                return Err(DropLinkError::Cancelled);
            }
            item = body_stream.next() => item,
        };

        let Some(chunk_res) = next_item else {
            break;
        };

        let chunk = match chunk_res {
            Ok(c) => c,
            Err(err) => {
                let _ = writer.flush().await;
                drop(writer);
                {
                    let mut guard = record.write().await;
                    guard.bytes_transferred = total_written;
                }
                let msg = format!("Upload stream interrupted: {err}");
                fail_record(&record, &events, msg.clone()).await;
                return Err(DropLinkError::Network(msg));
            }
        };

        let bytes = chunk.as_ref();
        if bytes.is_empty() {
            continue;
        }

        let next_total = total_written.saturating_add(bytes.len() as u64);
        if next_total > max_file_size_bytes {
            drop(writer);
            let _ = tokio::fs::remove_file(&part_path).await;
            let msg = format!(
                "Upload exceeded max allowed file size ({max_file_size_bytes} bytes)"
            );
            fail_record(&record, &events, msg.clone()).await;
            return Err(DropLinkError::PayloadTooLarge(msg));
        }
        if declared_size > 0 && next_total > declared_size {
            drop(writer);
            let _ = tokio::fs::remove_file(&part_path).await;
            let msg = format!(
                "Received {next_total} bytes, exceeding declared file size {declared_size}"
            );
            fail_record(&record, &events, msg.clone()).await;
            return Err(DropLinkError::BadRequest(msg));
        }

        writer.write_all(bytes).await?;
        if let Some(ref mut h) = hasher {
            h.update(bytes);
        }
        total_written = next_total;
        throttle.consume(bytes.len()).await;

        if tracker.should_emit() {
            let (speed, eta) = tracker.metrics(total_written);
            let (dto, api) = {
                let mut guard = record.write().await;
                guard.bytes_transferred = total_written;
                guard.speed_bytes_per_sec = speed;
                guard.eta_seconds = eta;
                guard.updated_at = now_unix_secs();
                (guard.to_dto(), guard.to_api_item())
            };
            events.emit_transfer_updated(&dto, &api, Some("transfer_progress"));
        }
    }

    if cancel_token.is_cancelled() {
        if pause_requested.load(Ordering::SeqCst) {
            let _ = writer.flush().await;
            drop(writer);
            pause_record(&record, &events, total_written).await;
            return Err(DropLinkError::Conflict("Transfer paused".into()));
        }
        drop(writer);
        let _ = tokio::fs::remove_file(&part_path).await;
        cancel_record(&record, &events).await;
        return Err(DropLinkError::Cancelled);
    }

    writer.flush().await?;
    let file = writer.into_inner();
    file.sync_data().await?;
    drop(file);

    if declared_size > 0 && total_written != declared_size {
        let msg = format!(
            "Incomplete upload: received {total_written} of {declared_size} bytes"
        );
        fail_record(&record, &events, msg.clone()).await;
        return Err(DropLinkError::BadRequest(msg));
    }

    let actual_sha = match hasher {
        Some(h) => h.finalize_hex(),
        None => compute_file_sha256_streaming(&part_path).await?,
    };

    let expected_effective = {
        let guard = record.read().await;
        expected_sha256.or_else(|| guard.expected_sha256.clone())
    };

    let sha_verified = if let Some(ref expected) = expected_effective {
        if !constant_time_eq(&actual_sha, expected) {
            let _ = tokio::fs::remove_file(&part_path).await;
            let msg = format!("SHA-256 mismatch: expected {expected}, got {actual_sha}");
            fail_record(&record, &events, msg.clone()).await;
            return Err(DropLinkError::BadRequest(msg));
        }
        true
    } else {
        false
    };

    let committed_path = match tokio::fs::rename(&part_path, &final_path).await {
        Ok(()) => final_path,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let raw = record.read().await.file_name.clone();
            let (alt_final, _, _) = unique_destination_path(&dest_dir, &raw)?;
            tokio::fs::rename(&part_path, &alt_final).await?;
            alt_final
        }
        Err(e) => return Err(DropLinkError::from(e)),
    };

    let (speed, _) = tracker.metrics(total_written);
    let avg_speed = total_written as f64 / tracker.started_at.elapsed().as_secs_f64().max(0.001);
    let finished_at = now_unix_secs();
    let (dto, api) = {
        let mut guard = record.write().await;
        guard.status = TransferStatus::Completed;
        guard.bytes_transferred = total_written;
        guard.file_size = total_written;
        guard.sha256 = Some(actual_sha);
        guard.sha256_verified = sha_verified;
        guard.speed_bytes_per_sec = speed;
        guard.average_speed_bytes_per_sec = avg_speed;
        guard.eta_seconds = Some(0);
        guard.error_message = None;
        guard.part_path = None;
        guard.final_path = Some(committed_path.clone());
        guard.local_path = Some(committed_path.to_string_lossy().to_string());
        guard.file_name = committed_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&guard.file_name)
            .to_string();
        guard.completed_at = Some(finished_at);
        guard.updated_at = finished_at;
        (guard.to_dto(), guard.to_api_item())
    };

    events.emit_transfer_updated(&dto, &api, Some("transfer_completed"));
    Ok(api)
}

struct DownloadStreamState {
    file: tokio::fs::File,
    buf: BytesMut,
    remaining: u64,
    bytes_sent_total: u64,
    total_size: u64,
    full_file_hasher: Option<Sha256Hasher>,
    tracker: ProgressTracker,
    throttle: BandwidthThrottle,
    record: Arc<RwLock<TransferRecord>>,
    events: Arc<EventHub>,
    storage: Option<Arc<StorageManager>>,
    _permit: OwnedSemaphorePermit,
    cancel_token: CancellationToken,
    pause_requested: Arc<AtomicBool>,
    finished: bool,
}

impl Drop for DownloadStreamState {
    fn drop(&mut self) {
        if self.finished || self.cancel_token.is_cancelled() {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let record = self.record.clone();
            let events = self.events.clone();
            handle.spawn(async move {
                let should_fail = {
                    let guard = record.read().await;
                    guard.status == TransferStatus::Transferring
                };
                if should_fail {
                    fail_record(&record, &events, "Download stream closed prematurely".into())
                        .await;
                }
            });
        }
    }
}

async fn complete_download(state: &mut DownloadStreamState) {
    state.finished = true;
    let is_full_completion = state.bytes_sent_total >= state.total_size;
    let computed_sha = state
        .full_file_hasher
        .take()
        .map(|h| h.finalize_hex());
    let (speed, _) = state.tracker.metrics(state.bytes_sent_total);
    let avg_speed = state.bytes_sent_total as f64 / state.tracker.started_at.elapsed().as_secs_f64().max(0.001);
    let finished_at = now_unix_secs();

    let (dto, api) = {
        let mut guard = state.record.write().await;
        guard.bytes_transferred = state.bytes_sent_total.max(guard.bytes_transferred);
        guard.speed_bytes_per_sec = speed;
        if let Some(sha) = computed_sha {
            if guard.sha256.is_none() {
                guard.sha256 = Some(sha);
            }
        }
        if is_full_completion {
            guard.status = TransferStatus::Completed;
            guard.sha256_verified = guard.sha256.is_some();
            guard.average_speed_bytes_per_sec = avg_speed;
            guard.completed_at = Some(finished_at);
            guard.eta_seconds = Some(0);
        }
        guard.updated_at = finished_at;
        (guard.to_dto(), guard.to_api_item())
    };

    if is_full_completion {
        if let Some(ref st) = state.storage {
            st.record_history_entry(dto.clone()).await;
        }
    }

    let ws_name = if is_full_completion {
        Some("transfer_completed")
    } else {
        Some("transfer_progress")
    };
    state.events.emit_transfer_updated(&dto, &api, ws_name);
}

#[allow(clippy::too_many_arguments)]
pub async fn build_download_stream(
    record: Arc<RwLock<TransferRecord>>,
    events: Arc<EventHub>,
    storage: Option<Arc<StorageManager>>,
    permit: OwnedSemaphorePermit,
    path: PathBuf,
    range: Option<ByteRange>,
    total_size: u64,
    speed_limit_bytes_per_sec: u64,
    cancel_token: CancellationToken,
    pause_requested: Arc<AtomicBool>,
) -> Result<BoxByteStream, DropLinkError> {
    let (start, len) = match range {
        Some(r) => (r.start, r.len()),
        None => (0, total_size),
    };

    let mut file = tokio::fs::File::open(&path).await?;
    if start > 0 {
        file.seek(SeekFrom::Start(start)).await?;
    }

    let needs_hash = {
        let mut guard = record.write().await;
        guard.status = TransferStatus::Transferring;
        guard.bytes_transferred = start;
        guard.error_message = None;
        if guard.started_at.is_none() {
            guard.started_at = Some(now_unix_secs());
        }
        guard.updated_at = now_unix_secs();
        let dto = guard.to_dto();
        let api = guard.to_api_item();
        let missing_hash = guard.sha256.is_none();
        drop(guard);
        events.emit_transfer_updated(&dto, &api, Some("transfer_progress"));
        missing_hash
    };

    let full_file_hasher = if start == 0 && len == total_size && needs_hash {
        Some(Sha256Hasher::new())
    } else {
        None
    };

    let state = DownloadStreamState {
        file,
        buf: BytesMut::with_capacity(STREAM_CHUNK_SIZE),
        remaining: len,
        bytes_sent_total: start,
        total_size,
        full_file_hasher,
        tracker: ProgressTracker::new(start, total_size),
        throttle: BandwidthThrottle::new(speed_limit_bytes_per_sec),
        record,
        events,
        storage,
        _permit: permit,
        cancel_token,
        pause_requested,
        finished: false,
    };

    let s = stream::unfold(state, |mut st| async move {
        if st.finished {
            return None;
        }
        if st.cancel_token.is_cancelled() {
            st.finished = true;
            if st.pause_requested.load(Ordering::SeqCst) {
                pause_record(&st.record, &st.events, st.bytes_sent_total).await;
                let err = std::io::Error::new(std::io::ErrorKind::Interrupted, "Transfer paused");
                return Some((Err(err), st));
            }
            cancel_record(&st.record, &st.events).await;
            let err = std::io::Error::new(std::io::ErrorKind::Interrupted, "Transfer cancelled");
            return Some((Err(err), st));
        }
        if st.remaining == 0 {
            complete_download(&mut st).await;
            return None;
        }

        let to_read = (st.remaining as usize).min(STREAM_CHUNK_SIZE);
        if st.buf.capacity() < to_read {
            st.buf.reserve(to_read - st.buf.capacity());
        }
        let read_res = tokio::select! {
            biased;
            _ = st.cancel_token.cancelled() => {
                st.finished = true;
                if st.pause_requested.load(Ordering::SeqCst) {
                    pause_record(&st.record, &st.events, st.bytes_sent_total).await;
                    let err = std::io::Error::new(std::io::ErrorKind::Interrupted, "Transfer paused");
                    return Some((Err(err), st));
                }
                cancel_record(&st.record, &st.events).await;
                let err = std::io::Error::new(std::io::ErrorKind::Interrupted, "Transfer cancelled");
                return Some((Err(err), st));
            }
            r = st.file.read_buf(&mut st.buf) => r,
        };

        match read_res {
            Ok(0) => {
                st.finished = true;
                fail_record(&st.record, &st.events, "Unexpected EOF while reading file".into())
                    .await;
                let err = std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "Unexpected EOF while reading file",
                );
                Some((Err(err), st))
            }
            Ok(n) => {
                let take_len = n.min(to_read);
                let chunk = st.buf.split_to(take_len).freeze();
                if let Some(ref mut h) = st.full_file_hasher {
                    h.update(&chunk);
                }
                st.remaining -= take_len as u64;
                st.bytes_sent_total += take_len as u64;
                st.throttle.consume(take_len).await;

                if st.remaining == 0 {
                    complete_download(&mut st).await;
                } else if st.tracker.should_emit() {
                    let (speed, eta) = st.tracker.metrics(st.bytes_sent_total);
                    let (dto, api) = {
                        let mut guard = st.record.write().await;
                        guard.bytes_transferred = st.bytes_sent_total;
                        guard.speed_bytes_per_sec = speed;
                        guard.eta_seconds = eta;
                        guard.updated_at = now_unix_secs();
                        (guard.to_dto(), guard.to_api_item())
                    };
                    st.events
                        .emit_transfer_updated(&dto, &api, Some("transfer_progress"));
                }

                Some((Ok(chunk), st))
            }
            Err(e) => {
                st.finished = true;
                fail_record(&st.record, &st.events, format!("File read failed: {e}")).await;
                Some((Err(e), st))
            }
        }
    });

    Ok(Box::pin(s))
}
