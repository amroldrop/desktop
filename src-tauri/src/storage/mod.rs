use std::path::{Path, PathBuf};

use tokio::sync::RwLock;

use crate::error::DropLinkError;
use crate::security::{protect_bytes, unprotect_bytes};
use crate::types::{AppSettings, ThemeMode, TrustedDeviceInfo, TrustedDeviceRecord};

pub const DEFAULT_PORT: u16 = 52431;
pub const DEFAULT_MAX_FILE_SIZE_BYTES: u64 = 10 * 1024 * 1024 * 1024; // 10 GiB

pub fn default_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("DropLink")
}

pub fn default_destination_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("DropLink")
}

pub fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Windows PC".to_string())
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            destination_dir: default_destination_dir().to_string_lossy().to_string(),
            max_file_size_bytes: DEFAULT_MAX_FILE_SIZE_BYTES,
            port: DEFAULT_PORT,
            device_name: default_device_name(),
            theme: ThemeMode::System,
        }
    }
}

pub struct StorageManager {
    data_dir: PathBuf,
    settings_path: PathBuf,
    devices_path: PathBuf,
    settings: RwLock<AppSettings>,
    trusted_devices: RwLock<Vec<TrustedDeviceRecord>>,
}

impl StorageManager {
    pub fn load_default() -> Result<Self, DropLinkError> {
        Self::load_from_dir(default_data_dir())
    }

    pub fn load_from_dir(data_dir: PathBuf) -> Result<Self, DropLinkError> {
        std::fs::create_dir_all(&data_dir)?;
        let settings_path = data_dir.join("settings.json");
        let devices_path = data_dir.join("trusted_devices.dpapi");

        let settings = if settings_path.exists() {
            let raw = std::fs::read_to_string(&settings_path)?;
            serde_json::from_str::<AppSettings>(&raw).unwrap_or_default()
        } else {
            let defaults = AppSettings::default();
            let serialized = serde_json::to_string_pretty(&defaults)?;
            std::fs::write(&settings_path, serialized)?;
            defaults
        };

        std::fs::create_dir_all(&settings.destination_dir)?;

        let trusted_devices = if devices_path.exists() {
            let cipher = std::fs::read(&devices_path)?;
            match unprotect_bytes(&cipher) {
                Ok(plain) if !plain.is_empty() => {
                    serde_json::from_slice::<Vec<TrustedDeviceRecord>>(&plain).unwrap_or_default()
                }
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };

        Ok(Self {
            data_dir,
            settings_path,
            devices_path,
            settings: RwLock::new(settings),
            trusted_devices: RwLock::new(trusted_devices),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub async fn get_settings(&self) -> AppSettings {
        self.settings.read().await.clone()
    }

    pub async fn update_settings(&self, mut next: AppSettings) -> Result<AppSettings, DropLinkError> {
        if next.port == 0 {
            return Err(DropLinkError::BadRequest(
                "Server port must be between 1 and 65535".into(),
            ));
        }
        if next.max_file_size_bytes == 0 {
            return Err(DropLinkError::BadRequest(
                "Max file size must be greater than 0".into(),
            ));
        }
        next.device_name = next.device_name.trim().to_string();
        if next.device_name.is_empty() {
            next.device_name = default_device_name();
        }
        next.destination_dir = next.destination_dir.trim().to_string();
        if next.destination_dir.is_empty() {
            return Err(DropLinkError::BadRequest(
                "Destination directory cannot be empty".into(),
            ));
        }
        std::fs::create_dir_all(&next.destination_dir)?;

        let json = serde_json::to_string_pretty(&next)?;
        tokio::fs::write(&self.settings_path, json).await?;
        *self.settings.write().await = next.clone();
        Ok(next)
    }

    pub async fn list_trusted_devices(&self, connected_device_id: Option<&str>) -> Vec<TrustedDeviceInfo> {
        let guard = self.trusted_devices.read().await;
        guard
            .iter()
            .map(|d| TrustedDeviceInfo {
                device_id: d.device_id.clone(),
                device_name: d.device_name.clone(),
                platform: d.platform.clone(),
                paired_at: d.paired_at,
                last_seen_at: d.last_seen_at,
                is_connected: connected_device_id == Some(d.device_id.as_str()),
            })
            .collect()
    }

    pub async fn get_device(&self, device_id: &str) -> Option<TrustedDeviceRecord> {
        self.trusted_devices
            .read()
            .await
            .iter()
            .find(|d| d.device_id == device_id)
            .cloned()
    }

    pub async fn find_by_auth_token(&self, token: &str) -> Option<TrustedDeviceRecord> {
        self.trusted_devices
            .read()
            .await
            .iter()
            .find(|d| crate::security::constant_time_eq(&d.auth_token, token))
            .cloned()
    }

    pub async fn upsert_trusted_device(&self, record: TrustedDeviceRecord) -> Result<(), DropLinkError> {
        let mut guard = self.trusted_devices.write().await;
        if let Some(existing) = guard.iter_mut().find(|d| d.device_id == record.device_id) {
            *existing = record;
        } else {
            guard.push(record);
        }
        self.persist_devices_locked(&guard).await
    }

    pub async fn touch_device(&self, device_id: &str, ts: u64) -> Result<(), DropLinkError> {
        let mut guard = self.trusted_devices.write().await;
        if let Some(existing) = guard.iter_mut().find(|d| d.device_id == device_id) {
            existing.last_seen_at = ts;
            self.persist_devices_locked(&guard).await?;
        }
        Ok(())
    }

    pub async fn remove_trusted_device(&self, device_id: &str) -> Result<bool, DropLinkError> {
        let mut guard = self.trusted_devices.write().await;
        let before = guard.len();
        guard.retain(|d| d.device_id != device_id);
        let removed = guard.len() != before;
        if removed {
            self.persist_devices_locked(&guard).await?;
        }
        Ok(removed)
    }

    async fn persist_devices_locked(
        &self,
        devices: &[TrustedDeviceRecord],
    ) -> Result<(), DropLinkError> {
        let plain = serde_json::to_vec(devices)?;
        let cipher = protect_bytes(&plain)?;
        tokio::fs::write(&self.devices_path, cipher).await?;
        Ok(())
    }
}
