use std::convert::Infallible;
use std::sync::Arc;

use axum::body::Bytes;
use futures_util::{stream, StreamExt};
use tempfile::TempDir;

use super::*;
use crate::error::DropLinkError;
use crate::events::EventHub;
use crate::security::sha256_hex;
use crate::types::{ApiTransferDirection, TransferStatus};

fn sha256_of(data: &[u8]) -> String {
    sha256_hex(data)
}

fn make_manager(dir: &TempDir) -> TransferManager {
    let events = Arc::new(EventHub::new());
    TransferManager::new(events, 50 * 1024 * 1024, dir.path().to_path_buf())
}

#[test]
fn test_path_sanitization_and_duplicate_filenames() {
    let tmp = TempDir::new().unwrap();

    assert!(matches!(
        unique_destination_path(tmp.path(), "../secret.txt"),
        Err(DropLinkError::InvalidFilename(_))
    ));
    assert!(matches!(
        unique_destination_path(tmp.path(), "sub/file.txt"),
        Err(DropLinkError::InvalidFilename(_))
    ));
    assert!(matches!(
        unique_destination_path(tmp.path(), r"sub\file.txt"),
        Err(DropLinkError::InvalidFilename(_))
    ));
    assert!(matches!(
        unique_destination_path(tmp.path(), "C:file.txt"),
        Err(DropLinkError::InvalidFilename(_))
    ));
    assert!(matches!(
        unique_destination_path(tmp.path(), "bad\0name.txt"),
        Err(DropLinkError::InvalidFilename(_))
    ));

    let (f0, p0, n0) = unique_destination_path(tmp.path(), "photo.jpg").unwrap();
    assert_eq!(n0, "photo.jpg");
    std::fs::write(&f0, b"first").unwrap();
    assert!(!p0.exists());

    let (f1, p1, n1) = unique_destination_path(tmp.path(), "photo.jpg").unwrap();
    assert_eq!(n1, "photo (1).jpg");
    std::fs::write(&p1, b"partial").unwrap();

    let (f2, _, n2) = unique_destination_path(tmp.path(), "photo.jpg").unwrap();
    assert_eq!(n2, "photo (2).jpg");
    assert_ne!(f1, f2);
}

#[test]
fn test_disk_space_and_range_parsing() {
    let tmp = TempDir::new().unwrap();
    let avail = available_disk_space_bytes(tmp.path()).unwrap();
    assert!(avail > 0);
    assert!(matches!(
        check_disk_space(tmp.path(), u64::MAX),
        Err(DropLinkError::InsufficientStorage(_))
    ));

    assert_eq!(
        parse_http_range("bytes=0-99", 500).unwrap(),
        ByteRange { start: 0, end: 99 }
    );
    assert_eq!(
        parse_http_range("bytes=250-", 500).unwrap(),
        ByteRange { start: 250, end: 499 }
    );
    assert_eq!(
        parse_http_range("bytes=-50", 500).unwrap(),
        ByteRange { start: 450, end: 499 }
    );
    assert_eq!(
        parse_http_range("bytes=400-9999", 500).unwrap(),
        ByteRange { start: 400, end: 499 }
    );

    assert!(matches!(
        parse_http_range("bytes=500-600", 500),
        Err(DropLinkError::RangeNotSatisfiable(_))
    ));
    assert!(matches!(
        parse_http_range("bytes=200-100", 500),
        Err(DropLinkError::RangeNotSatisfiable(_))
    ));
    assert!(matches!(
        parse_http_range("bytes=0-10", 0),
        Err(DropLinkError::RangeNotSatisfiable(_))
    ));
    assert!(matches!(
        parse_http_range("items=0-10", 100),
        Err(DropLinkError::RangeNotSatisfiable(_))
    ));
}

#[tokio::test]
async fn test_streaming_upload_and_duplicate_commit() {
    let tmp = TempDir::new().unwrap();
    let mgr = make_manager(&tmp);

    // 200 KiB payload across multiple chunks (> 64 KiB buffer)
    let payload: Vec<u8> = (0..200 * 1024).map(|i| (i % 251) as u8).collect();
    let expected_sha = sha256_of(&payload);

    let created = mgr
        .create_api_transfer(CreateTransferRequest {
            file_name: "archive.bin".into(),
            file_size: payload.len() as u64,
            mime_type: Some("application/octet-stream".into()),
            direction: Some(ApiTransferDirection::Upload),
            sha256: Some(expected_sha.clone()),
            ..Default::default()
        })
        .await
        .unwrap();

    let chunks: Vec<Result<Bytes, Infallible>> = payload
        .chunks(32 * 1024)
        .map(|c| Ok(Bytes::copy_from_slice(c)))
        .collect();

    let finished = mgr
        .handle_upload_stream(
            &created.transfer_id,
            stream::iter(chunks),
            Some(expected_sha.clone()),
            0,
        )
        .await
        .unwrap();

    assert_eq!(finished.status, TransferStatus::Completed);
    assert_eq!(finished.bytes_transferred, payload.len() as u64);
    assert_eq!(finished.sha256.as_deref(), Some(expected_sha.as_str()));
    assert!(finished.sha256_verified);

    let saved_path = tmp.path().join("archive.bin");
    assert!(saved_path.exists());
    assert!(!tmp.path().join("archive.bin.part").exists());
    assert_eq!(std::fs::read(&saved_path).unwrap(), payload);

    // Second upload with same filename produces `archive (1).bin`
    let second = mgr
        .create_api_transfer(CreateTransferRequest {
            file_name: "archive.bin".into(),
            file_size: 4,
            mime_type: None,
            direction: Some(ApiTransferDirection::Upload),
            sha256: None,
            ..Default::default()
        })
        .await
        .unwrap();
    let second_done = mgr
        .handle_upload_stream(
            &second.transfer_id,
            stream::iter(vec![Ok::<_, Infallible>(Bytes::from_static(b"test"))]),
            None,
            0,
        )
        .await
        .unwrap();
    assert_eq!(second_done.file_name, "archive (1).bin");
    assert!(tmp.path().join("archive (1).bin").exists());
}

#[tokio::test]
async fn test_upload_sha256_mismatch_rejects_and_cleans_part() {
    let tmp = TempDir::new().unwrap();
    let mgr = make_manager(&tmp);

    let payload = b"integrity-check-data";
    let wrong_sha = "0".repeat(64);

    let created = mgr
        .create_api_transfer(CreateTransferRequest {
            file_name: "corrupt.dat".into(),
            file_size: payload.len() as u64,
            mime_type: None,
            direction: Some(ApiTransferDirection::Upload),
            sha256: None,
            ..Default::default()
        })
        .await
        .unwrap();

    let res = mgr
        .handle_upload_stream(
            &created.transfer_id,
            stream::iter(vec![Ok::<_, Infallible>(Bytes::from_static(payload))]),
            Some(wrong_sha),
            0,
        )
        .await;

    assert!(matches!(res, Err(DropLinkError::BadRequest(_))));
    assert!(!tmp.path().join("corrupt.dat").exists());
    assert!(!tmp.path().join("corrupt.dat.part").exists());

    let item = mgr.get_api_item(&created.transfer_id).await.unwrap();
    assert_eq!(item.status, TransferStatus::Failed);
}

#[tokio::test]
async fn test_upload_resume_with_x_offset() {
    let tmp = TempDir::new().unwrap();
    let mgr = make_manager(&tmp);

    let payload = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let expected_sha = sha256_of(payload);

    let created = mgr
        .create_api_transfer(CreateTransferRequest {
            file_name: "resumable.txt".into(),
            file_size: payload.len() as u64,
            mime_type: None,
            direction: Some(ApiTransferDirection::Upload),
            sha256: Some(expected_sha.clone()),
            ..Default::default()
        })
        .await
        .unwrap();

    let split = 10usize;
    let first_attempt = stream::iter(vec![
        Ok::<Bytes, &'static str>(Bytes::copy_from_slice(&payload[..split])),
        Err("simulated drop"),
    ]);

    let err = mgr
        .handle_upload_stream(&created.transfer_id, first_attempt, None, 0)
        .await;
    assert!(matches!(err, Err(DropLinkError::Network(_))));
    assert!(tmp.path().join("resumable.txt.part").exists());

    let resume_stream = stream::iter(vec![Ok::<Bytes, Infallible>(Bytes::copy_from_slice(
        &payload[split..],
    ))]);
    let done = mgr
        .handle_upload_stream(&created.transfer_id, resume_stream, None, split as u64)
        .await
        .unwrap();

    assert_eq!(done.status, TransferStatus::Completed);
    assert!(done.sha256_verified);
    assert_eq!(std::fs::read(tmp.path().join("resumable.txt")).unwrap(), payload);
}

#[tokio::test]
async fn test_streaming_download_full_and_range() {
    let tmp = TempDir::new().unwrap();
    let src_dir = TempDir::new().unwrap();
    let mgr = make_manager(&tmp);

    let payload: Vec<u8> = (0..150_000).map(|i| (i % 199) as u8).collect();
    let expected_sha = sha256_of(&payload);
    let src_file = src_dir.path().join("video.mp4");
    std::fs::write(&src_file, &payload).unwrap();

    let queued = mgr
        .queue_desktop_files(vec![src_file.to_string_lossy().to_string()])
        .await
        .unwrap();
    assert_eq!(queued.len(), 1);
    let transfer_id = queued[0].transfer_id.clone();

    // Partial range download
    let partial = mgr
        .prepare_download(&transfer_id, Some("bytes=100-199"))
        .await
        .unwrap();
    assert_eq!(partial.content_length, 100);
    assert_eq!(
        partial.content_range_header().as_deref(),
        Some("bytes 100-199/150000")
    );
    assert_eq!(partial.file_sha256.as_deref(), Some(expected_sha.as_str()));

    let mut partial_bytes = Vec::new();
    let mut partial_stream = partial.stream;
    while let Some(chunk) = partial_stream.next().await {
        partial_bytes.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(partial_bytes, &payload[100..200]);

    // Full download
    let full = mgr.prepare_download(&transfer_id, None).await.unwrap();
    let mut full_bytes = Vec::new();
    let mut full_stream = full.stream;
    while let Some(chunk) = full_stream.next().await {
        full_bytes.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(full_bytes, payload);

    let dto = mgr.get_dto(&transfer_id).await.unwrap();
    assert_eq!(dto.status, TransferStatus::Completed);
    assert!(dto.sha256_verified);
}

#[tokio::test]
async fn test_upload_cancellation_cleans_up_part_file() {
    let tmp = TempDir::new().unwrap();
    let mgr = Arc::new(make_manager(&tmp));

    let created = mgr
        .create_api_transfer(CreateTransferRequest {
            file_name: "cancel_me.bin".into(),
            file_size: 1024 * 1024,
            mime_type: None,
            direction: Some(ApiTransferDirection::Upload),
            sha256: None,
            ..Default::default()
        })
        .await
        .unwrap();

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(4);
    tx.send(Ok(Bytes::from(vec![42u8; 4096]))).await.unwrap();

    let mgr_clone = mgr.clone();
    let id_clone = created.transfer_id.clone();
    let upload_task = tokio::spawn(async move {
        let body = stream::unfold(rx, |mut r| async move { r.recv().await.map(|item| (item, r)) });
        mgr_clone
            .handle_upload_stream(&id_clone, body, None, 0)
            .await
    });

    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    let cancelled_dto = mgr.cancel_transfer(&created.transfer_id).await.unwrap();
    assert_eq!(cancelled_dto.status, TransferStatus::Cancelled);

    let upload_res = upload_task.await.unwrap();
    assert!(matches!(upload_res, Err(DropLinkError::Cancelled)));
    assert!(!tmp.path().join("cancel_me.bin").exists());
    assert!(!tmp.path().join("cancel_me.bin.part").exists());
}

#[tokio::test]
async fn test_folder_relative_path_security_and_recursive_queue() {
    let tmp = TempDir::new().unwrap();
    let src_root = TempDir::new().unwrap();
    let mgr = make_manager(&tmp);

    // Reject traversal / invalid relative paths
    assert!(matches!(
        sanitize_relative_path("photos/../secret.jpg"),
        Err(DropLinkError::InvalidFilename(_))
    ));
    assert!(matches!(
        sanitize_relative_path("/etc/passwd"),
        Err(DropLinkError::InvalidFilename(_))
    ));
    assert!(matches!(
        sanitize_relative_path(r"sub\file.txt"),
        Err(DropLinkError::InvalidFilename(_))
    ));
    assert!(matches!(
        sanitize_relative_path("C:evil.txt"),
        Err(DropLinkError::InvalidFilename(_))
    ));

    // Create a nested folder tree to queue recursively
    let album = src_root.path().join("TripPhotos");
    let nested = album.join("Day1");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(album.join("cover.jpg"), b"cover-bytes").unwrap();
    std::fs::write(nested.join("img01.jpg"), b"img01-bytes").unwrap();

    let queued = mgr
        .queue_desktop_files(vec![album.to_string_lossy().to_string()])
        .await
        .unwrap();
    assert_eq!(queued.len(), 2);
    let rels: Vec<_> = queued
        .iter()
        .filter_map(|d| d.relative_path.as_deref())
        .collect();
    assert!(rels.contains(&"TripPhotos/cover.jpg"));
    assert!(rels.contains(&"TripPhotos/Day1/img01.jpg"));
    assert!(queued.iter().all(|d| d.batch_id.is_some()));

    // Upload with relative_path stores safely under nested destination subdir
    let payload = b"nested-upload-payload";
    let expected_sha = sha256_of(payload);
    let up = mgr
        .create_api_transfer(CreateTransferRequest {
            file_name: "img01.jpg".into(),
            file_size: payload.len() as u64,
            direction: Some(ApiTransferDirection::Upload),
            sha256: Some(expected_sha.clone()),
            relative_path: Some("TripPhotos/Day1/img01.jpg".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    let done = mgr
        .handle_upload_stream(
            &up.transfer_id,
            stream::iter(vec![Ok::<_, Infallible>(Bytes::from_static(payload))]),
            Some(expected_sha),
            0,
        )
        .await
        .unwrap();
    assert_eq!(done.status, TransferStatus::Completed);
    assert_eq!(
        std::fs::read(tmp.path().join("TripPhotos").join("Day1").join("img01.jpg")).unwrap(),
        payload
    );
}

#[tokio::test]
async fn test_pause_and_resume_preserves_part_and_completes() {
    let tmp = TempDir::new().unwrap();
    let mgr = Arc::new(make_manager(&tmp));

    let payload = b"hello-pause-resume-world";
    let expected_sha = sha256_of(payload);
    let created = mgr
        .create_api_transfer(CreateTransferRequest {
            file_name: "pause_me.bin".into(),
            file_size: payload.len() as u64,
            direction: Some(ApiTransferDirection::Upload),
            sha256: Some(expected_sha),
            ..Default::default()
        })
        .await
        .unwrap();

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(4);
    let split = 10usize;
    tx.send(Ok(Bytes::copy_from_slice(&payload[..split])))
        .await
        .unwrap();

    let mgr_clone = mgr.clone();
    let id_clone = created.transfer_id.clone();
    let upload_task = tokio::spawn(async move {
        let body = stream::unfold(rx, |mut r| async move { r.recv().await.map(|item| (item, r)) });
        mgr_clone
            .handle_upload_stream(&id_clone, body, None, 0)
            .await
    });

    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    let paused = mgr.pause_transfer(&created.transfer_id).await.unwrap();
    assert_eq!(paused.status, TransferStatus::Paused);
    let _ = upload_task.await.unwrap();
    assert!(tmp.path().join("pause_me.bin.part").exists());

    let resumed = mgr.resume_transfer(&created.transfer_id).await.unwrap();
    assert_eq!(resumed.status, TransferStatus::Pending);

    let rest = stream::iter(vec![Ok::<_, Infallible>(Bytes::copy_from_slice(
        &payload[split..],
    ))]);
    let done = mgr
        .handle_upload_stream(&created.transfer_id, rest, None, split as u64)
        .await
        .unwrap();
    assert_eq!(done.status, TransferStatus::Completed);
    assert!(done.sha256_verified);
    assert_eq!(std::fs::read(tmp.path().join("pause_me.bin")).unwrap(), payload);
}

#[tokio::test]
async fn test_bandwidth_throttling_paces_upload() {
    let tmp = TempDir::new().unwrap();
    let mgr = make_manager(&tmp);
    // Limit to ~0.5 MiB/s (524,288 bytes/s); 200 KiB should take >= ~300 ms
    mgr.update_speed_limit_mb_per_sec(0.5).await;

    let payload = vec![7u8; 200 * 1024];
    let created = mgr
        .create_api_transfer(CreateTransferRequest {
            file_name: "throttled.bin".into(),
            file_size: payload.len() as u64,
            direction: Some(ApiTransferDirection::Upload),
            ..Default::default()
        })
        .await
        .unwrap();

    let chunks: Vec<Result<Bytes, Infallible>> = payload
        .chunks(32 * 1024)
        .map(|c| Ok(Bytes::copy_from_slice(c)))
        .collect();
    let start = std::time::Instant::now();
    let done = mgr
        .handle_upload_stream(&created.transfer_id, stream::iter(chunks), None, 0)
        .await
        .unwrap();
    let elapsed = start.elapsed();

    assert_eq!(done.status, TransferStatus::Completed);
    assert!(
        elapsed.as_millis() >= 250,
        "Expected throttled upload to take >= 250ms, took {}ms",
        elapsed.as_millis()
    );
}
