use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use droplink_lib::security::{ensure_crypto_provider, sha256_hex};
use droplink_lib::storage::StorageManager;
use droplink_lib::types::{AppSettings, ThemeMode};
use droplink_lib::AppState;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error as TlsError, SignatureScheme};
use tempfile::TempDir;

#[derive(Debug)]
struct PinnedFingerprintVerifier {
    expected_fingerprint: String,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for PinnedFingerprintVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let actual = sha256_hex(end_entity.as_ref());
        if actual == self.expected_fingerprint {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(TlsError::General(format!(
                "TLS pin mismatch: expected {}, got {actual}",
                self.expected_fingerprint
            )))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub fn build_pinned_tls_config(expected_fingerprint: &str) -> ClientConfig {
    ensure_crypto_provider();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PinnedFingerprintVerifier {
        expected_fingerprint: expected_fingerprint.to_string(),
        provider: provider.clone(),
    });

    ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("valid TLS protocol versions")
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth()
}

#[allow(dead_code)]
pub async fn setup_test_server() -> (TempDir, Arc<AppState>, reqwest::Client, String, String) {
    let temp = TempDir::new().expect("temp dir");
    let data_dir = temp.path().join("data");
    let download_dir = temp.path().join("downloads");
    std::fs::create_dir_all(&download_dir).expect("create download dir");

    let storage = StorageManager::load_from_dir(data_dir).expect("load storage");
    storage
        .update_settings(AppSettings {
            destination_dir: download_dir.to_string_lossy().to_string(),
            max_file_size_bytes: 50 * 1024 * 1024,
            port: 52431,
            device_name: "TestWinPC".to_string(),
            theme: ThemeMode::System,
            ..Default::default()
        })
        .await
        .expect("update settings");

    let state = AppState::initialize_with_storage(storage).await;
    let status = state
        .start_server_with_bind(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
        .await
        .expect("start test HTTPS server");
    assert!(status.running);
    assert!(status.port > 0);
    let fingerprint = status.fingerprint.expect("TLS fingerprint");
    assert_eq!(fingerprint.len(), 64);

    let tls_cfg = build_pinned_tls_config(&fingerprint);
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(tls_cfg)
        .build()
        .expect("build pinned reqwest client");

    let base_url = format!("https://127.0.0.1:{}", status.port);
    (temp, state, client, base_url, fingerprint)
}
