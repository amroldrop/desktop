use std::net::{IpAddr, Ipv4Addr};
use std::path::{Component, Path, PathBuf};
use std::sync::Once;

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum_server::tls_rustls::RustlsConfig;
use rand::RngCore;
use rcgen::{CertificateParams, DnType, KeyPair, SanType, PKCS_ECDSA_P256_SHA256};
use ring::digest::{Context, SHA256};
use subtle::ConstantTimeEq;

use crate::error::DropLinkError;
use crate::types::TrustedDeviceRecord;

static CRYPTO_INIT: Once = Once::new();

pub fn ensure_crypto_provider() {
    CRYPTO_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[derive(Clone)]
pub struct TlsIdentity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    pub fingerprint: String,
    pub subject_alt_names: Vec<String>,
}

impl TlsIdentity {
    /// Generates a runtime ECDSA P-256 self-signed TLS certificate with SANs for
    /// all provided local IPv4 addresses plus `127.0.0.1` and `localhost`.
    pub fn generate(hosts: &[String]) -> Result<Self, DropLinkError> {
        ensure_crypto_provider();

        let key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
            .map_err(|e| DropLinkError::Internal(format!("Key generation failed: {e}")))?;

        let mut params = CertificateParams::default();
        params
            .distinguished_name
            .push(DnType::CommonName, "DropLink Local Server");
        params
            .distinguished_name
            .push(DnType::OrganizationName, "DropLink");

        let mut san_strings = Vec::new();
        let mut sans = Vec::new();

        // Always include localhost and loopback IPv4 for local verification & health checks.
        sans.push(SanType::DnsName("localhost".try_into().map_err(|e| {
            DropLinkError::Internal(format!("Invalid SAN localhost: {e}"))
        })?));
        san_strings.push("localhost".to_string());

        let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        sans.push(SanType::IpAddress(loopback));
        san_strings.push(loopback.to_string());

        for h in hosts {
            let trimmed = h.trim();
            if trimmed.is_empty() || san_strings.iter().any(|existing| existing == trimmed) {
                continue;
            }
            if let Ok(ip) = trimmed.parse::<IpAddr>() {
                sans.push(SanType::IpAddress(ip));
                san_strings.push(trimmed.to_string());
            } else if let Ok(dns) = trimmed.to_string().try_into() {
                sans.push(SanType::DnsName(dns));
                san_strings.push(trimmed.to_string());
            }
        }

        params.subject_alt_names = sans;

        let cert = params
            .self_signed(&key_pair)
            .map_err(|e| DropLinkError::Internal(format!("Certificate signing failed: {e}")))?;

        let cert_der = cert.der().to_vec();
        let key_der = key_pair.serialize_der();
        let fingerprint = sha256_hex(&cert_der);

        Ok(Self {
            cert_der,
            key_der,
            fingerprint,
            subject_alt_names: san_strings,
        })
    }

    pub async fn to_rustls_config(&self) -> Result<RustlsConfig, DropLinkError> {
        ensure_crypto_provider();
        RustlsConfig::from_der(vec![self.cert_der.clone()], self.key_der.clone())
            .await
            .map_err(|e| DropLinkError::Internal(format!("Failed to build RustlsConfig: {e}")))
    }
}

/// Incremental hardware-accelerated SHA-256 hasher backed by `ring` (SHA-NI / AVX2 / NEON).
pub struct Sha256Hasher {
    ctx: Context,
}

impl Default for Sha256Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256Hasher {
    #[inline]
    pub fn new() -> Self {
        Self {
            ctx: Context::new(&SHA256),
        }
    }

    #[inline]
    pub fn update(&mut self, data: &[u8]) {
        self.ctx.update(data);
    }

    #[inline]
    pub fn finalize_hex(self) -> String {
        hex::encode(self.ctx.finish().as_ref())
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(ring::digest::digest(&SHA256, data).as_ref())
}

pub fn generate_random_hex(num_bytes: usize) -> String {
    let mut bytes = vec![0u8; num_bytes];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn generate_session_id() -> String {
    generate_random_hex(16)
}

pub fn generate_pairing_token() -> String {
    generate_random_hex(32)
}

pub fn generate_auth_token() -> String {
    generate_random_hex(32)
}

pub fn generate_reconnect_secret() -> String {
    generate_random_hex(32)
}

pub fn generate_transfer_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Constant-time string equality comparison for tokens and secrets.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    ab.ct_eq(bb).into()
}

/// Sanitizes an incoming filename and strictly rejects path traversal, drive prefixes,
/// path separators, NUL bytes, and empty/dot-only names.
pub fn sanitize_filename(raw: &str) -> Result<String, DropLinkError> {
    if raw.contains('\0') {
        return Err(DropLinkError::InvalidFilename(
            "Filename contains NUL byte".to_string(),
        ));
    }

    if raw.contains('/') || raw.contains('\\') {
        return Err(DropLinkError::InvalidFilename(
            "Filename must not contain path separators".to_string(),
        ));
    }

    if raw.contains("..") {
        let mut components = Path::new(raw).components();
        if components.any(|c| matches!(c, Component::ParentDir)) || raw == ".." {
            return Err(DropLinkError::InvalidFilename(
                "Path traversal ('..') is not allowed".to_string(),
            ));
        }
    }

    // Reject Windows drive prefix like "C:foo"
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(DropLinkError::InvalidFilename(
            "Drive prefixes are not allowed in filenames".to_string(),
        ));
    }

    let trimmed = raw.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err(DropLinkError::InvalidFilename(
            "Filename is empty or invalid".to_string(),
        ));
    }

    let mut sanitized = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
            sanitized.push('_');
        } else {
            sanitized.push(ch);
        }
    }

    let sanitized = sanitized.trim().trim_end_matches(['.', ' ']).to_string();
    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        return Err(DropLinkError::InvalidFilename(
            "Filename became empty after sanitization".to_string(),
        ));
    }

    // Guard Windows reserved device names (CON, PRN, AUX, NUL, COM1..9, LPT1..9)
    let stem = Path::new(&sanitized)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&sanitized)
        .to_ascii_uppercase();

    let is_reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );

    let final_name = if is_reserved {
        format!("_{sanitized}")
    } else {
        sanitized
    };

    if final_name.len() > 240 {
        // Keep extension if possible while staying safely under MAX_PATH
        let ext = Path::new(&final_name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let max_stem = 240usize.saturating_sub(ext.len());
        let stem_part: String = final_name.chars().take(max_stem).collect();
        Ok(format!("{stem_part}{ext}"))
    } else {
        Ok(final_name)
    }
}

/// Sanitizes a multi-segment forward-slash relative path (e.g. `photos/2026/img.jpg`)
/// for folder transfers. Rejects leading slashes, backslashes, `..`, NUL, drive prefixes,
/// and reserved Windows filenames in every path component.
pub fn sanitize_relative_path(raw: &str) -> Result<Vec<String>, DropLinkError> {
    if raw.contains('\0') {
        return Err(DropLinkError::InvalidFilename(
            "Relative path contains NUL byte".into(),
        ));
    }
    if raw.contains('\\') || raw.starts_with('/') {
        return Err(DropLinkError::InvalidFilename(
            "Relative path must use forward slashes without leading '/'".into(),
        ));
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(DropLinkError::InvalidFilename(
            "Drive prefixes are not allowed in relative paths".into(),
        ));
    }

    let mut clean_segments = Vec::new();
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(DropLinkError::InvalidFilename(format!(
                "Invalid path segment '{seg}' in relative path"
            )));
        }
        clean_segments.push(sanitize_filename(seg)?);
    }

    if clean_segments.is_empty() {
        return Err(DropLinkError::InvalidFilename(
            "Relative path cannot be empty".into(),
        ));
    }
    if clean_segments.len() > 16 {
        return Err(DropLinkError::InvalidFilename(
            "Relative path exceeds maximum nesting depth (16)".into(),
        ));
    }
    Ok(clean_segments)
}

/// Resolves a sanitized filename inside `dest_dir`, verifying no escape outside `dest_dir`.
pub fn resolve_safe_destination_path(
    dest_dir: &Path,
    raw_filename: &str,
) -> Result<PathBuf, DropLinkError> {
    let clean_name = sanitize_filename(raw_filename)?;
    std::fs::create_dir_all(dest_dir)?;
    let canonical_dir = std::fs::canonicalize(dest_dir)?;
    let candidate = canonical_dir.join(&clean_name);

    if candidate.parent() != Some(canonical_dir.as_path()) {
        return Err(DropLinkError::InvalidFilename(
            "Resolved path escaped destination directory".to_string(),
        ));
    }

    Ok(candidate)
}

/// Allocates a collision-free final path (`file.ext`, `file (1).ext`, ...) and corresponding `.part` path,
/// optionally nested under `relative_path` for folder transfers.
pub fn allocate_unique_paths_in_subdir(
    dest_dir: &Path,
    raw_filename: &str,
    relative_path: Option<&str>,
    policy: crate::types::CollisionPolicy,
) -> Result<(PathBuf, PathBuf, String), DropLinkError> {
    std::fs::create_dir_all(dest_dir)?;
    let canonical_root = std::fs::canonicalize(dest_dir)?;

    let (target_dir, clean_name) = match relative_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(rel) => {
            let mut segments = sanitize_relative_path(rel)?;
            let leaf = segments.pop().ok_or_else(|| {
                DropLinkError::InvalidFilename("Relative path missing filename".into())
            })?;
            let mut current = canonical_root.clone();
            for dir_seg in segments {
                current = current.join(&dir_seg);
                if current.exists() {
                    let meta = std::fs::symlink_metadata(&current)?;
                    if meta.file_type().is_symlink() || !meta.is_dir() {
                        return Err(DropLinkError::InvalidFilename(format!(
                            "Unsafe or non-directory path segment '{dir_seg}'"
                        )));
                    }
                } else {
                    std::fs::create_dir(&current)?;
                }
            }
            let canonical_sub = std::fs::canonicalize(&current)?;
            if !canonical_sub.starts_with(&canonical_root) {
                return Err(DropLinkError::InvalidFilename(
                    "Resolved subdirectory escaped destination directory".into(),
                ));
            }
            (canonical_sub, leaf)
        }
        None => (canonical_root.clone(), sanitize_filename(raw_filename)?),
    };

    if matches!(policy, crate::types::CollisionPolicy::Overwrite) {
        let final_path = target_dir.join(&clean_name);
        let part_path = target_dir.join(format!("{clean_name}.part"));
        if final_path.parent() != Some(target_dir.as_path()) {
            return Err(DropLinkError::InvalidFilename(
                "Resolved path escaped destination directory".to_string(),
            ));
        }
        return Ok((final_path, part_path, clean_name));
    }

    let stem = Path::new(&clean_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&clean_name)
        .to_string();
    let ext = Path::new(&clean_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();

    let mut counter: u32 = 0;
    loop {
        let candidate_name = if counter == 0 {
            clean_name.clone()
        } else {
            format!("{stem} ({counter}){ext}")
        };
        let final_path = target_dir.join(&candidate_name);
        let part_path = target_dir.join(format!("{candidate_name}.part"));

        if final_path.parent() != Some(target_dir.as_path()) {
            return Err(DropLinkError::InvalidFilename(
                "Resolved path escaped destination directory".to_string(),
            ));
        }

        if !final_path.exists() && !part_path.exists() {
            return Ok((final_path, part_path, candidate_name));
        }
        counter = counter
            .checked_add(1)
            .ok_or_else(|| DropLinkError::Internal("Too many duplicate files".to_string()))?;
    }
}

/// Allocates a collision-free final path (`file.ext`, `file (1).ext`, ...) and corresponding `.part` path.
pub fn allocate_unique_paths(
    dest_dir: &Path,
    raw_filename: &str,
) -> Result<(PathBuf, PathBuf, String), DropLinkError> {
    allocate_unique_paths_in_subdir(
        dest_dir,
        raw_filename,
        None,
        crate::types::CollisionPolicy::Rename,
    )
}

/// Protects sensitive bytes using Windows DPAPI (`CryptProtectData`).
#[cfg(windows)]
pub fn protect_bytes(plain: &[u8]) -> Result<Vec<u8>, DropLinkError> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    if plain.is_empty() {
        return Ok(Vec::new());
    }

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptProtectData(
            &in_blob,
            windows::core::PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| DropLinkError::Internal(format!("DPAPI CryptProtectData failed: {e}")))?;

        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let encrypted = slice.to_vec();
        let _ = LocalFree(HLOCAL(out_blob.pbData as *mut core::ffi::c_void));
        Ok(encrypted)
    }
}

/// Unprotects DPAPI-encrypted bytes using Windows `CryptUnprotectData`.
#[cfg(windows)]
pub fn unprotect_bytes(cipher: &[u8]) -> Result<Vec<u8>, DropLinkError> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    if cipher.is_empty() {
        return Ok(Vec::new());
    }

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: cipher.len() as u32,
        pbData: cipher.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| DropLinkError::Internal(format!("DPAPI CryptUnprotectData failed: {e}")))?;

        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let plain = slice.to_vec();
        let _ = LocalFree(HLOCAL(out_blob.pbData as *mut core::ffi::c_void));
        Ok(plain)
    }
}

#[cfg(not(windows))]
pub fn protect_bytes(plain: &[u8]) -> Result<Vec<u8>, DropLinkError> {
    Ok(plain.to_vec())
}

#[cfg(not(windows))]
pub fn unprotect_bytes(cipher: &[u8]) -> Result<Vec<u8>, DropLinkError> {
    Ok(cipher.to_vec())
}

/// Extracts Bearer token from HTTP `Authorization` header.
pub fn extract_bearer_token(headers: &axum::http::HeaderMap) -> Option<String> {
    let val = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let trimmed = val.trim();
    if let Some(rest) = trimmed.strip_prefix("Bearer ") {
        let token = rest.trim();
        if !token.is_empty() {
            return Some(token.to_string());
        }
    }
    None
}

/// Authenticated device extracted from `Authorization: Bearer <auth_token>` for Axum routes.
#[derive(Debug, Clone)]
pub struct AuthenticatedDevice {
    pub device: TrustedDeviceRecord,
}

/// Trait implemented by our `AppState` so the security extractor stays decoupled from `server`.
pub trait AuthVerifier: Send + Sync {
    fn verify_auth_token(
        &self,
        token: &str,
    ) -> impl std::future::Future<Output = Option<TrustedDeviceRecord>> + Send;
}

impl<S> FromRequestParts<S> for AuthenticatedDevice
where
    S: AuthVerifier + Send + Sync,
{
    type Rejection = DropLinkError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let token = extract_bearer_token(&parts.headers).ok_or_else(|| {
            DropLinkError::Unauthorized("Missing or malformed Authorization Bearer token".into())
        })?;

        let device = state
            .verify_auth_token(&token)
            .await
            .ok_or_else(|| DropLinkError::Unauthorized("Invalid or revoked auth token".into()))?;

        Ok(Self { device })
    }
}
