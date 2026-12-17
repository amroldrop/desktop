mod common;

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::time::Instant;

use droplink_lib::security::{sha256_hex, Sha256Hasher};
use droplink_lib::storage::StorageManager;
use droplink_lib::types::{AppSettings, ThemeMode};
use droplink_lib::AppState;
use futures_util::stream;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufWriter};

#[cfg(windows)]
fn process_working_set_mb() -> (f64, f64) {
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[link(name = "psapi")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(
            process: isize,
            ppsmemcounters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }

    let mut pmc = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        ..Default::default()
    };
    unsafe {
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
            return (
                pmc.working_set_size as f64 / (1024.0 * 1024.0),
                pmc.peak_working_set_size as f64 / (1024.0 * 1024.0),
            );
        }
    }
    (0.0, 0.0)
}

#[cfg(not(windows))]
fn process_working_set_mb() -> (f64, f64) {
    (0.0, 0.0)
}

fn create_patterned_file(path: &Path, total_bytes: usize) -> String {
    let mut file = std::fs::File::create(path).expect("create bench file");
    let block: Vec<u8> = (0..1024 * 1024).map(|i| ((i * 37 + 13) % 251) as u8).collect();
    let mut hasher = Sha256Hasher::new();
    let mut remaining = total_bytes;
    while remaining > 0 {
        let n = remaining.min(block.len());
        file.write_all(&block[..n]).expect("write bench block");
        hasher.update(&block[..n]);
        remaining -= n;
    }
    file.flush().expect("flush bench file");
    hasher.finalize_hex()
}

async fn bench_chunk_size_disk_and_hash(path: &Path, out_path: &Path, chunk_size: usize) -> (f64, f64) {
    let meta = tokio::fs::metadata(path).await.unwrap();
    let total_mb = meta.len() as f64 / (1024.0 * 1024.0);

    // Measure streaming file read + SHA-256 + buffered write
    let t0 = Instant::now();
    let mut reader = tokio::fs::File::open(path).await.unwrap();
    let out_file = tokio::fs::File::create(out_path).await.unwrap();
    let mut writer = BufWriter::with_capacity(chunk_size, out_file);
    let mut hasher = Sha256Hasher::new();
    let mut buf = vec![0u8; chunk_size];
    loop {
        let n = reader.read(&mut buf).await.unwrap();
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n]).await.unwrap();
        hasher.update(&buf[..n]);
    }
    writer.flush().await.unwrap();
    let _digest = hasher.finalize_hex();
    let with_hash_secs = t0.elapsed().as_secs_f64().max(0.0001);

    // Measure streaming file read + buffered write WITHOUT SHA-256 (to isolate hash overhead)
    let t1 = Instant::now();
    let mut reader2 = tokio::fs::File::open(path).await.unwrap();
    let out_file2 = tokio::fs::File::create(out_path).await.unwrap();
    let mut writer2 = BufWriter::with_capacity(chunk_size, out_file2);
    loop {
        let n = reader2.read(&mut buf).await.unwrap();
        if n == 0 {
            break;
        }
        writer2.write_all(&buf[..n]).await.unwrap();
    }
    writer2.flush().await.unwrap();
    let no_hash_secs = t1.elapsed().as_secs_f64().max(0.0001);

    (total_mb / with_hash_secs, total_mb / no_hash_secs)
}

async fn run_tls_transfer_bench(
    client: &reqwest::Client,
    base_url: &str,
    auth_token: &str,
    source_path: &Path,
    file_name: &str,
    file_size: u64,
    expected_sha: &str,
    stream_chunk_bytes: usize,
) -> (f64, f64) {
    // 1. Streaming Upload (Android -> Windows simulation)
    let create_up: Value = client
        .post(format!("{base_url}/api/v1/transfers"))
        .bearer_auth(auth_token)
        .json(&json!({
            "file_name": file_name,
            "file_size": file_size,
            "direction": "upload",
            "sha256": expected_sha
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let up_id = create_up["transfer"]["transfer_id"].as_str().unwrap().to_string();

    let file = tokio::fs::File::open(source_path).await.unwrap();
    let body_stream = stream::unfold((file, vec![0u8; stream_chunk_bytes]), |(mut f, mut buf)| async move {
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                let bytes = bytes::Bytes::copy_from_slice(&buf[..n]);
                Some((Ok::<_, std::io::Error>(bytes), (f, buf)))
            }
            Err(e) => Some((Err(e), (f, buf))),
        }
    });

    let t_up = Instant::now();
    let up_res: Value = client
        .post(format!("{base_url}/api/v1/transfers/{up_id}/upload"))
        .bearer_auth(auth_token)
        .header("x-file-sha256", expected_sha)
        .body(reqwest::Body::wrap_stream(body_stream))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let up_secs = t_up.elapsed().as_secs_f64().max(0.0001);
    assert_eq!(up_res["transfer"]["status"], "completed");
    assert_eq!(up_res["transfer"]["sha256_verified"], true);

    // 2. Streaming Download (Windows -> Android simulation)
    let t_dl = Instant::now();
    let mut dl_resp = client
        .get(format!("{base_url}/api/v1/transfers/{up_id}/download"))
        .bearer_auth(auth_token)
        .send()
        .await
        .unwrap();
    assert_eq!(dl_resp.status(), 200);
    let mut dl_hasher = Sha256Hasher::new();
    let mut dl_bytes: u64 = 0;
    while let Some(chunk) = dl_resp.chunk().await.unwrap() {
        dl_hasher.update(&chunk);
        dl_bytes += chunk.len() as u64;
    }
    let dl_secs = t_dl.elapsed().as_secs_f64().max(0.0001);
    assert_eq!(dl_bytes, file_size);
    assert_eq!(dl_hasher.finalize_hex(), expected_sha);

    let mb = file_size as f64 / (1024.0 * 1024.0);
    (mb / up_secs, mb / dl_secs)
}

#[tokio::test]
#[ignore = "Performance benchmark — run explicitly with --release --ignored --nocapture"]
async fn benchmark_buffers_throughput_and_memory() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data_dir = tmp.path().join("data");
    let download_dir = tmp.path().join("downloads");
    let src_dir = tmp.path().join("sources");
    std::fs::create_dir_all(&download_dir).unwrap();
    std::fs::create_dir_all(&src_dir).unwrap();

    // Create 100 MiB test file for buffer benchmarking
    let path_100m = src_dir.join("bench_100m.bin");
    let sha_100m = create_patterned_file(&path_100m, 100 * 1024 * 1024);
    let scratch_out = src_dir.join("scratch_out.bin");

    println!("=== BUFFER SIZE BENCHMARK (100 MiB Disk Read/Write + SHA-256) ===");
    for &kb in &[64usize, 256, 512, 1024] {
        let (with_hash, no_hash) =
            bench_chunk_size_disk_and_hash(&path_100m, &scratch_out, kb * 1024).await;
        let overhead_pct = ((no_hash - with_hash) / no_hash) * 100.0;
        println!(
            "  chunk={kb:>4} KiB | with_sha256={with_hash:7.2} MB/s | no_sha256={no_hash:7.2} MB/s | hash_overhead={overhead_pct:5.2}%"
        );
    }
    let _ = std::fs::remove_file(&scratch_out);

    let storage = StorageManager::load_from_dir(data_dir).unwrap();
    storage
        .update_settings(AppSettings {
            destination_dir: download_dir.to_string_lossy().to_string(),
            max_file_size_bytes: 2 * 1024 * 1024 * 1024,
            port: 52431,
            device_name: "BenchWinPC".to_string(),
            theme: ThemeMode::System,
            ..Default::default()
        })
        .await
        .unwrap();

    let state = AppState::initialize_with_storage(storage).await;
    let srv = state
        .start_server_with_bind(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
        .await
        .unwrap();
    let session = state.regenerate_pairing_session().await.unwrap();
    let fingerprint = srv.fingerprint.clone().unwrap();
    let base_url = format!("https://127.0.0.1:{}", srv.port);
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(common::build_pinned_tls_config(&fingerprint))
        .build()
        .unwrap();

    let pair_resp: Value = client
        .post(format!("{base_url}/api/v1/pair"))
        .json(&json!({
            "session_id": session.session_id,
            "token": session.token,
            "device_id": "bench-device",
            "device_name": "Bench Android",
            "platform": "android"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let auth_token = pair_resp["auth_token"].as_str().unwrap().to_string();

    // Small file (256 KiB)
    let path_small = src_dir.join("small_256k.bin");
    let small_bytes = vec![0x5Au8; 256 * 1024];
    std::fs::write(&path_small, &small_bytes).unwrap();
    let sha_small = sha256_hex(&small_bytes);
    let (up_s, dl_s) = run_tls_transfer_bench(
        &client,
        &base_url,
        &auth_token,
        &path_small,
        "small_256k.bin",
        small_bytes.len() as u64,
        &sha_small,
        64 * 1024,
    )
    .await;
    let (rss_s, peak_s) = process_working_set_mb();
    println!(
        "=== TLS LOOPBACK SMALL (256 KiB) === upload={up_s:.2} MB/s, download={dl_s:.2} MB/s | RSS={rss_s:.2} MB, PeakRSS={peak_s:.2} MB"
    );

    // 100 MiB transfer
    let (up_100, dl_100) = run_tls_transfer_bench(
        &client,
        &base_url,
        &auth_token,
        &path_100m,
        "bench_100m.bin",
        100 * 1024 * 1024,
        &sha_100m,
        256 * 1024,
    )
    .await;
    let (rss_100, peak_100) = process_working_set_mb();
    println!(
        "=== TLS LOOPBACK 100 MiB === upload={up_100:.2} MB/s, download={dl_100:.2} MB/s | RSS={rss_100:.2} MB, PeakRSS={peak_100:.2} MB"
    );

    // Clean 100M uploaded copy before 1 GiB test
    let _ = std::fs::remove_file(&path_100m);
    let _ = std::fs::remove_file(download_dir.join("bench_100m.bin"));

    // 1 GiB transfer
    let path_1g = src_dir.join("bench_1024m.bin");
    let sha_1g = create_patterned_file(&path_1g, 1024 * 1024 * 1024);
    let (up_1g, dl_1g) = run_tls_transfer_bench(
        &client,
        &base_url,
        &auth_token,
        &path_1g,
        "bench_1024m.bin",
        1024 * 1024 * 1024,
        &sha_1g,
        256 * 1024,
    )
    .await;
    let (rss_1g, peak_1g) = process_working_set_mb();
    println!(
        "=== TLS LOOPBACK 1 GiB === upload={up_1g:.2} MB/s, download={dl_1g:.2} MB/s | RSS={rss_1g:.2} MB, PeakRSS={peak_1g:.2} MB"
    );

    assert!(!state.stop_server().await.running);
}
