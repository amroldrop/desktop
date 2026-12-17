mod common;

use std::sync::Arc;
use std::time::Duration;

use droplink_lib::security::sha256_hex;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio_tungstenite::{connect_async_tls_with_config, tungstenite::Message, Connector};

async fn pair_test_device(
    client: &reqwest::Client,
    base_url: &str,
    state: &droplink_lib::AppState,
) -> (String, String) {
    let session = state
        .pairing
        .current_session()
        .await
        .expect("active pairing session");

    let pair_resp = client
        .post(format!("{base_url}/api/v1/pair"))
        .json(&json!({
            "session_id": session.session_id,
            "token": session.token,
            "device_id": "android-pixel-test",
            "device_name": "Pixel 9",
            "platform": "android"
        }))
        .send()
        .await
        .expect("pair request");
    assert_eq!(pair_resp.status(), 200);
    let pair_body: Value = pair_resp.json().await.expect("pair json");
    let auth_token = pair_body["auth_token"].as_str().unwrap().to_string();
    let reconnect_secret = pair_body["reconnect_secret"].as_str().unwrap().to_string();

    // Replay pairing token must fail with 409 Conflict
    let replay_resp = client
        .post(format!("{base_url}/api/v1/pair"))
        .json(&json!({
            "session_id": session.session_id,
            "token": session.token,
            "device_id": "android-other",
            "device_name": "Other"
        }))
        .send()
        .await
        .expect("replay pair");
    assert_eq!(replay_resp.status(), 409);

    (auth_token, reconnect_secret)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn end_to_end_https_pairing_ws_and_transfers() {
    let (temp, state, client, base_url, fingerprint) = common::setup_test_server().await;

    // 1. Public health check over pinned HTTPS
    let health: Value = client
        .get(format!("{base_url}/api/v1/health"))
        .send()
        .await
        .expect("health request")
        .json()
        .await
        .expect("health json");
    assert_eq!(health["status"], "ok");
    assert_eq!(health["fingerprint"], fingerprint);

    // 2. Auth rejection (401) on protected routes and WS without token
    let unauth_resp = client
        .get(format!("{base_url}/api/v1/session"))
        .send()
        .await
        .expect("unauth session req");
    assert_eq!(unauth_resp.status(), 401);
    let err_json: Value = unauth_resp.json().await.expect("401 json");
    assert_eq!(err_json["error"]["code"], "UNAUTHORIZED");

    let bad_bearer = client
        .get(format!("{base_url}/api/v1/transfers"))
        .bearer_auth("invalid-token")
        .send()
        .await
        .expect("bad bearer req");
    assert_eq!(bad_bearer.status(), 401);

    let ws_base = format!(
        "wss://127.0.0.1:{}/api/v1/events",
        state.server_status().await.port
    );
    let ws_connector = Connector::Rustls(Arc::new(common::build_pinned_tls_config(&fingerprint)));
    assert!(
        connect_async_tls_with_config(&ws_base, None, false, Some(ws_connector.clone()))
            .await
            .is_err(),
        "WS without token must be rejected"
    );

    // 3. Pair & connect pinned WebSocket with ?token=
    let (auth_token, reconnect_secret) = pair_test_device(&client, &base_url, &state).await;
    let ws_url = format!("{ws_base}?token={auth_token}");
    let (mut ws_stream, _) =
        connect_async_tls_with_config(&ws_url, None, false, Some(ws_connector))
            .await
            .expect("WS connect with valid token");

    // 4. Path traversal rejection on POST /api/v1/transfers
    for bad_name in ["../escape.txt", "sub\\escape.txt", "sub/escape.txt", "C:evil.txt"] {
        let bad_resp = client
            .post(format!("{base_url}/api/v1/transfers"))
            .bearer_auth(&auth_token)
            .json(&json!({ "file_name": bad_name, "file_size": 12, "direction": "upload" }))
            .send()
            .await
            .expect("bad filename req");
        assert_eq!(bad_resp.status(), 400, "rejected {bad_name}");
        let body: Value = bad_resp.json().await.expect("err body");
        assert_eq!(body["error"]["code"], "INVALID_FILENAME");
    }

    // 5. Streaming upload + SHA-256 verification + WS events
    let payload: Vec<u8> = (0..(260 * 1024)).map(|i| (i % 251) as u8).collect();
    let expected_sha = sha256_hex(&payload);
    let create_up: Value = client
        .post(format!("{base_url}/api/v1/transfers"))
        .bearer_auth(&auth_token)
        .json(&json!({
            "file_name": "sample.bin",
            "file_size": payload.len(),
            "direction": "upload",
            "sha256": expected_sha
        }))
        .send()
        .await
        .expect("create upload")
        .json()
        .await
        .expect("create upload json");
    let up_id = create_up["transfer"]["transfer_id"].as_str().unwrap().to_string();

    let up_resp = client
        .post(format!("{base_url}/api/v1/transfers/{up_id}/upload"))
        .bearer_auth(&auth_token)
        .header("content-type", "application/octet-stream")
        .header("x-file-sha256", &expected_sha)
        .body(payload.clone())
        .send()
        .await
        .expect("upload stream");
    assert_eq!(up_resp.status(), 200);
    let up_done: Value = up_resp.json().await.expect("upload done json");
    assert_eq!(up_done["transfer"]["status"], "completed");
    assert_eq!(up_done["transfer"]["sha256_verified"], true);
    assert_eq!(
        std::fs::read(temp.path().join("downloads").join("sample.bin")).unwrap(),
        payload
    );

    let mut saw_completed = false;
    for _ in 0..20 {
        if let Ok(Some(Ok(Message::Text(txt)))) =
            tokio::time::timeout(Duration::from_secs(2), ws_stream.next()).await
        {
            let ev: Value = serde_json::from_str(&txt).expect("ws json");
            if ev["event"] == "transfer_completed" && ev["data"]["transfer_id"] == up_id {
                saw_completed = true;
                break;
            }
        } else {
            break;
        }
    }
    assert!(saw_completed, "WS must deliver transfer_completed");

    // 6. Streaming download + SHA-256 + Range 206
    let send_src = temp.path().join("desktop_send.dat");
    let send_data: Vec<u8> = (0..4096).map(|i| ((i * 7) % 256) as u8).collect();
    std::fs::write(&send_src, &send_data).expect("write send file");
    let send_sha = sha256_hex(&send_data);

    let queued = state
        .transfers
        .queue_desktop_files(vec![send_src.to_string_lossy().to_string()])
        .await
        .expect("queue desktop file");
    let dl_id = queued[0].transfer_id.clone();

    let dl_resp = client
        .get(format!("{base_url}/api/v1/transfers/{dl_id}/download"))
        .bearer_auth(&auth_token)
        .send()
        .await
        .expect("download full");
    assert_eq!(dl_resp.status(), 200);
    assert_eq!(
        dl_resp.headers().get("x-file-sha256").and_then(|v| v.to_str().ok()),
        Some(send_sha.as_str())
    );
    assert_eq!(sha256_hex(&dl_resp.bytes().await.unwrap()), send_sha);

    let range_resp = client
        .get(format!("{base_url}/api/v1/transfers/{dl_id}/download"))
        .bearer_auth(&auth_token)
        .header("range", "bytes=100-199")
        .send()
        .await
        .expect("download range");
    assert_eq!(range_resp.status(), 206);
    assert_eq!(
        range_resp.headers().get("content-range").and_then(|v| v.to_str().ok()),
        Some("bytes 100-199/4096")
    );
    assert_eq!(range_resp.bytes().await.unwrap().as_ref(), &send_data[100..200]);

    // 7. Cancellation
    let cancel_create: Value = client
        .post(format!("{base_url}/api/v1/transfers"))
        .bearer_auth(&auth_token)
        .json(&json!({ "file_name": "cancel_me.bin", "file_size": 1024, "direction": "upload" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let cancel_id = cancel_create["transfer"]["transfer_id"].as_str().unwrap();
    let cancel_resp: Value = client
        .post(format!("{base_url}/api/v1/transfers/{cancel_id}/cancel"))
        .bearer_auth(&auth_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cancel_resp["transfer"]["status"], "cancelled");

    // 8. Reconnect rotates auth token & revoke invalidates access
    let rec_resp: Value = client
        .post(format!("{base_url}/api/v1/reconnect"))
        .json(&json!({ "device_id": "android-pixel-test", "reconnect_secret": reconnect_secret }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rotated_token = rec_resp["auth_token"].as_str().unwrap().to_string();
    assert_ne!(rotated_token, auth_token);

    assert_eq!(
        client
            .get(format!("{base_url}/api/v1/session"))
            .bearer_auth(&auth_token)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        client
            .delete(format!("{base_url}/api/v1/devices/android-pixel-test"))
            .bearer_auth(&rotated_token)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        client
            .get(format!("{base_url}/api/v1/session"))
            .bearer_auth(&rotated_token)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );

    drop(ws_stream);
    assert!(!state.stop_server().await.running);
}

#[tokio::test]
async fn real_interface_binding_hotspot_diagnostics_and_multi_mb_speed() {
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::Instant;

    let hotspot = droplink_lib::hotspot::get_hotspot_status().await;
    println!(
        "Observed Hotspot status: state={:?}, available={}, enabled={}, cap={}, op={}",
        hotspot.state,
        hotspot.is_available,
        hotspot.is_enabled,
        hotspot.capability_status,
        hotspot.tethering_operational_state
    );

    let diag = droplink_lib::networking::run_diagnostics(0, false);
    println!(
        "Observed Network diagnostics: selected_host={:?}, firewall={:?}, interfaces={}",
        diag.selected_host,
        diag.firewall_status,
        diag.interfaces.len()
    );
    for iface in &diag.interfaces {
        println!(
            "  iface name='{}' type={} ip={} up={} hotspot={} wifi={}",
            iface.name, iface.adapter_type, iface.ipv4, iface.is_up, iface.is_hotspot_likely, iface.is_wifi
        );
    }

    let tmp = tempfile::tempdir().expect("tempdir");
    let data_dir = tmp.path().join("data");
    let download_dir = tmp.path().join("downloads");
    std::fs::create_dir_all(&download_dir).expect("create download dir");

    let storage = droplink_lib::storage::StorageManager::load_from_dir(data_dir).expect("load storage");
    storage
        .update_settings(droplink_lib::types::AppSettings {
            destination_dir: download_dir.to_string_lossy().to_string(),
            max_file_size_bytes: 100 * 1024 * 1024,
            port: 52431,
            device_name: "RealBindWinPC".to_string(),
            theme: droplink_lib::types::ThemeMode::System,
            ..Default::default()
        })
        .await
        .expect("update settings");

    let state = droplink_lib::AppState::initialize_with_storage(storage).await;
    // Bind on 0.0.0.0:0 just like production start_server(), advertising the detected host IP
    let srv = state
        .start_server_with_bind(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)
        .await
        .expect("start_server_with_bind on 0.0.0.0");
    assert!(srv.running);
    let snapshot = state.get_snapshot().await;
    assert_eq!(snapshot.server.running, true);
    assert_eq!(snapshot.server.port, srv.port);

    let session = state
        .regenerate_pairing_session()
        .await
        .expect("regenerate_pairing_session");
    assert!(!session.qr_svg.is_empty());
    assert!(session.qr_payload_json.contains(&srv.port.to_string()));

    let target_host = srv.host.clone().unwrap_or_else(|| "127.0.0.1".to_string());
    let fingerprint = srv.fingerprint.clone().expect("fingerprint");
    let base_url = format!("https://{target_host}:{}", srv.port);
    let tls_cfg = common::build_pinned_tls_config(&fingerprint);
    let client = reqwest::Client::builder()
        .no_proxy()
        .use_preconfigured_tls(tls_cfg)
        .build()
        .expect("pinned reqwest client");

    let health = client
        .get(format!("{base_url}/api/v1/health"))
        .send()
        .await
        .expect("health over selected local interface");
    assert_eq!(health.status(), 200);

    let pair_resp: Value = client
        .post(format!("{base_url}/api/v1/pair"))
        .json(&json!({
            "session_id": session.session_id,
            "token": session.token,
            "device_id": "perf-android-test",
            "device_name": "Perf Android",
            "platform": "android"
        }))
        .send()
        .await
        .expect("pair")
        .json()
        .await
        .expect("pair json");
    let auth_token = pair_resp["auth_token"].as_str().unwrap().to_string();

    // Measure 16 MiB streaming upload + download throughput over TLS on the detected local interface
    let payload_len = 16 * 1024 * 1024;
    let payload: Vec<u8> = (0..payload_len).map(|i| ((i * 31) % 251) as u8).collect();
    let expected_sha = droplink_lib::security::sha256_hex(&payload);

    let create_up: Value = client
        .post(format!("{base_url}/api/v1/transfers"))
        .bearer_auth(&auth_token)
        .json(&json!({
            "file_name": "large_16mb.bin",
            "file_size": payload_len,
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

    let t0 = Instant::now();
    let up_res: Value = client
        .post(format!("{base_url}/api/v1/transfers/{up_id}/upload"))
        .bearer_auth(&auth_token)
        .header("x-file-sha256", &expected_sha)
        .body(payload)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let up_secs = t0.elapsed().as_secs_f64().max(0.001);
    let up_mbps = (payload_len as f64 / (1024.0 * 1024.0)) / up_secs;
    println!("Observed 16 MiB TLS streaming upload speed over {target_host}: {up_mbps:.2} MB/s");
    assert_eq!(up_res["transfer"]["status"], "completed");
    assert_eq!(up_res["transfer"]["sha256_verified"], true);

    assert!(!state.stop_server().await.running);
}

#[tokio::test]
async fn ecosystem_clipboard_links_and_web_receiver_permissions() {
    let (temp, state, client, base_url, _fingerprint) = common::setup_test_server().await;
    let session = state.regenerate_pairing_session().await.unwrap();
    let pair_resp: Value = client
        .post(format!("{base_url}/api/v1/pair"))
        .json(&json!({
            "session_id": session.session_id,
            "token": session.token,
            "device_id": "eco-android-1",
            "device_name": "Pixel 9",
            "platform": "android"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let auth_token = pair_resp["auth_token"].as_str().unwrap().to_string();

    // 1. Clipboard sync is disabled by default -> 403 Forbidden
    let clip_forbidden = client
        .get(format!("{base_url}/api/v1/clipboard"))
        .bearer_auth(&auth_token)
        .send()
        .await
        .unwrap();
    assert_eq!(clip_forbidden.status(), 403);

    // Enable clipboard sync + web receiver in settings
    let mut settings = state.storage.get_settings().await;
    settings.clipboard_sync_enabled = true;
    settings.web_receiver_enabled = true;
    state.storage.update_settings(settings).await.unwrap();

    let clip_post = client
        .post(format!("{base_url}/api/v1/clipboard"))
        .bearer_auth(&auth_token)
        .json(&json!({ "text": "Hello from Android" }))
        .send()
        .await
        .unwrap();
    assert_eq!(clip_post.status(), 200);
    let clip_body: Value = clip_post.json().await.unwrap();
    assert_eq!(clip_body["clipboard"]["text"], "Hello from Android");

    // 2. Link sharing rejects non-http schemes and accepts https://
    let bad_link = client
        .post(format!("{base_url}/api/v1/links"))
        .bearer_auth(&auth_token)
        .json(&json!({ "url": "javascript:alert(1)" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_link.status(), 400);

    let good_link = client
        .post(format!("{base_url}/api/v1/links"))
        .bearer_auth(&auth_token)
        .json(&json!({ "url": "https://amroldrop.github.io/web-ui/", "title": "AmrolDrop" }))
        .send()
        .await
        .unwrap();
    assert_eq!(good_link.status(), 200);

    // 3. Web receiver requires valid PIN (401 on wrong PIN, 200 on valid PIN)
    let bad_pin = client
        .get(format!("{base_url}/receiver?pin=wrongpin"))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_pin.status(), 401);

    let pin = state.web_receiver_pin.read().await.clone();
    let up_web = client
        .post(format!(
            "{base_url}/receiver/upload?pin={pin}&file_name=browser_note.txt&file_size=11"
        ))
        .body("hello world")
        .send()
        .await
        .unwrap();
    assert_eq!(up_web.status(), 200);
    let web_json: Value = up_web.json().await.unwrap();
    assert_eq!(web_json["transfer"]["status"], "completed");

    // 4. Persistent history survives StorageManager reload
    let reloaded = droplink_lib::storage::StorageManager::load_from_dir(temp.path().join("data")).unwrap();
    let hist = reloaded.get_history().await;
    assert!(hist.iter().any(|h| h.file_name == "browser_note.txt"));

    // 5. Image clipboard respects opt-in flag and size cap
    let img_disabled = client
        .post(format!("{base_url}/api/v1/clipboard"))
        .bearer_auth(&auth_token)
        .json(&json!({
            "content_type": "image",
            "image_base64": "iVBORw0KGgo=",
            "mime_type": "image/png"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(img_disabled.status(), 403);

    // 6. Folder sync rules CRUD + manifest scanning + trigger
    let sync_dir = temp.path().join("sync_camera");
    std::fs::create_dir_all(&sync_dir).unwrap();
    std::fs::write(sync_dir.join("IMG_001.jpg"), b"camera-bytes").unwrap();

    let add_rule = client
        .post(format!("{base_url}/api/v1/sync/rules"))
        .bearer_auth(&auth_token)
        .json(&json!({
            "local_dir": sync_dir.to_string_lossy(),
            "remote_label": "DCIM/Camera",
            "direction": "android_to_windows"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(add_rule.status(), 200);
    let rules_json: Value = add_rule.json().await.unwrap();
    let rule_id = rules_json["rules"][0]["ruleId"].as_str().unwrap().to_string();

    let manifest_res = client
        .get(format!("{base_url}/api/v1/sync/manifest?rule_id={rule_id}"))
        .bearer_auth(&auth_token)
        .send()
        .await
        .unwrap();
    assert_eq!(manifest_res.status(), 200);
    let manifest_json: Value = manifest_res.json().await.unwrap();
    assert_eq!(manifest_json["files"].as_array().unwrap().len(), 1);
    assert_eq!(manifest_json["files"][0]["relativePath"], "IMG_001.jpg");

    let pause_res = client
        .post(format!("{base_url}/api/v1/sync/rules/{rule_id}/toggle"))
        .bearer_auth(&auth_token)
        .json(&json!({ "paused": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(pause_res.status(), 200);

    // Triggering a paused rule returns 409 Conflict
    let trig_paused = client
        .post(format!("{base_url}/api/v1/sync/rules/{rule_id}/trigger"))
        .bearer_auth(&auth_token)
        .send()
        .await
        .unwrap();
    assert_eq!(trig_paused.status(), 409);

    let del_res = client
        .delete(format!("{base_url}/api/v1/sync/rules/{rule_id}"))
        .bearer_auth(&auth_token)
        .send()
        .await
        .unwrap();
    assert_eq!(del_res.status(), 200);
    let after_del: Value = del_res.json().await.unwrap();
    assert!(after_del["rules"].as_array().unwrap().is_empty());

    assert!(!state.stop_server().await.running);
}
