use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    Disconnected,
    HotspotStarting,
    HotspotReady,
    ServerStarting,
    WaitingForPairing,
    Pairing,
    Connected,
    Transferring,
    ConnectionLost,
    Reconnecting,
    SessionExpired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotspotOperationalState {
    Unavailable,
    Off,
    Starting,
    Active,
    Stopping,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotspotStatus {
    pub state: HotspotOperationalState,
    pub is_available: bool,
    pub is_enabled: bool,
    pub can_start_programmatically: bool,
    pub ssid: Option<String>,
    pub passphrase: Option<String>,
    pub max_client_count: Option<u32>,
    pub client_count: Option<u32>,
    pub tethering_operational_state: String,
    pub capability_status: String,
    pub message: String,
    pub manual_instructions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub description: String,
    pub adapter_type: String,
    pub ipv4: String,
    pub prefix_length: u8,
    pub is_hotspot_likely: bool,
    pub is_wifi: bool,
    pub is_up: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirewallStatus {
    Ok,
    Warning,
    Blocked,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkDiagnostics {
    pub interfaces: Vec<NetworkInterfaceInfo>,
    pub selected_host: Option<String>,
    pub port_bindable: bool,
    pub firewall_status: FirewallStatus,
    pub firewall_message: String,
    pub reachability_hints: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub running: bool,
    pub host: Option<String>,
    pub port: u16,
    pub fingerprint: Option<String>,
    pub started_at: Option<u64>,
    pub error: Option<String>,
}

/// Canonical QR payload JSON encoded into the QR code (snake_case as specified by DropLink v1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QrPayload {
    pub version: u32,
    pub host: String,
    pub port: u16,
    pub session_id: String,
    pub token: String,
    pub fingerprint: String,
    pub device_name: String,
    pub expires_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingSessionInfo {
    pub session_id: String,
    pub token: String,
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
    pub device_name: String,
    pub expires_at: u64,
    pub qr_payload_json: String,
    pub qr_svg: String,
    pub qr_svg_data_uri: String,
}

/// Persisted trusted device record (contains sensitive secrets; never sent directly to UI/API).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustedDeviceRecord {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub auth_token: String,
    pub reconnect_secret: String,
    pub paired_at: u64,
    pub last_seen_at: u64,
}

/// Safe public representation of a trusted device for Tauri UI (camelCase).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedDeviceInfo {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub paired_at: u64,
    pub last_seen_at: u64,
    pub is_connected: bool,
}

/// Safe public representation of a trusted device for HTTP/WS API (snake_case).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiDeviceInfo {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub paired_at: u64,
    pub last_seen_at: u64,
    pub is_connected: bool,
}

impl From<&TrustedDeviceInfo> for ApiDeviceInfo {
    fn from(v: &TrustedDeviceInfo) -> Self {
        Self {
            device_id: v.device_id.clone(),
            device_name: v.device_name.clone(),
            platform: v.platform.clone(),
            paired_at: v.paired_at,
            last_seen_at: v.last_seen_at,
            is_connected: v.is_connected,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiTransferDirection {
    /// Android -> Windows
    Upload,
    /// Windows -> Android
    Download,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopTransferDirection {
    /// Windows -> Android
    Send,
    /// Android -> Windows
    Receive,
}

impl From<ApiTransferDirection> for DesktopTransferDirection {
    fn from(value: ApiTransferDirection) -> Self {
        match value {
            ApiTransferDirection::Upload => DesktopTransferDirection::Receive,
            ApiTransferDirection::Download => DesktopTransferDirection::Send,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStatus {
    Pending,
    Transferring,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CollisionPolicy {
    #[default]
    Rename,
    Skip,
    Overwrite,
}

/// HTTP/WS API transfer item (snake_case).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferItem {
    pub transfer_id: String,
    pub file_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<String>,
    pub file_size: u64,
    pub bytes_transferred: u64,
    pub mime_type: String,
    pub direction: ApiTransferDirection,
    pub status: TransferStatus,
    #[serde(default)]
    pub priority: i32,
    pub sha256: Option<String>,
    pub sha256_verified: bool,
    pub speed_bytes_per_sec: f64,
    #[serde(default)]
    pub average_speed_bytes_per_sec: f64,
    pub eta_seconds: Option<u64>,
    pub supports_range: bool,
    pub error_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<u64>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Tauri IPC transfer DTO (camelCase).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferDto {
    pub transfer_id: String,
    pub file_name: String,
    pub relative_path: Option<String>,
    pub batch_id: Option<String>,
    pub file_size: u64,
    pub bytes_transferred: u64,
    pub mime_type: String,
    pub direction: DesktopTransferDirection,
    pub status: TransferStatus,
    pub priority: i32,
    pub sha256: Option<String>,
    pub sha256_verified: bool,
    pub speed_bytes_per_sec: f64,
    pub average_speed_bytes_per_sec: f64,
    pub eta_seconds: Option<u64>,
    pub supports_range: bool,
    pub local_path: Option<String>,
    pub error_message: Option<String>,
    pub started_at: Option<u64>,
    pub completed_at: Option<u64>,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

fn default_true() -> bool {
    true
}

fn default_clipboard_text_type() -> String {
    "text".to_string()
}

pub fn default_max_clipboard_image_bytes() -> u64 {
    10 * 1024 * 1024
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub destination_dir: String,
    pub max_file_size_bytes: u64,
    pub port: u16,
    pub device_name: String,
    pub theme: ThemeMode,
    #[serde(default)]
    pub clipboard_sync_enabled: bool,
    #[serde(default)]
    pub clipboard_image_sync_enabled: bool,
    #[serde(default = "default_max_clipboard_image_bytes")]
    pub clipboard_max_image_bytes: u64,
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,
    #[serde(default)]
    pub web_receiver_enabled: bool,
    #[serde(default)]
    pub collision_policy: CollisionPolicy,
    /// Optional bandwidth throttle in MB/s (0.0 = unlimited).
    #[serde(default)]
    pub speed_limit_mb_per_sec: f64,
    /// Windows Explorer "Send with AmrolDrop" right-click menu registration state.
    #[serde(default)]
    pub context_menu_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardEntry {
    #[serde(default = "default_clipboard_text_type")]
    pub content_type: String,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_base64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub byte_size: u64,
    pub source_device: String,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedLinkEntry {
    pub link_id: String,
    pub url: String,
    pub title: Option<String>,
    pub source_device: String,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebReceiverStatus {
    pub enabled: bool,
    pub url: Option<String>,
    pub pin: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSyncRule {
    pub rule_id: String,
    pub local_dir: String,
    pub remote_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_uri: Option<String>,
    pub direction: String,
    pub enabled: bool,
    #[serde(default)]
    pub paused: bool,
    pub last_sync_at: Option<u64>,
    #[serde(default)]
    pub files_synced: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncManifestFileEntry {
    pub relative_path: String,
    pub file_size: u64,
    pub modified_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStateSnapshot {
    pub lifecycle_state: LifecycleState,
    pub hotspot: HotspotStatus,
    pub network: NetworkDiagnostics,
    pub server: ServerStatus,
    pub session: Option<PairingSessionInfo>,
    pub connected_device: Option<TrustedDeviceInfo>,
    pub trusted_devices: Vec<TrustedDeviceInfo>,
    pub transfers: Vec<TransferDto>,
    pub settings: AppSettings,
    pub clipboard: Option<ClipboardEntry>,
    pub shared_links: Vec<SharedLinkEntry>,
    pub web_receiver: WebReceiverStatus,
    pub sync_rules: Vec<FolderSyncRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsEventEnvelope {
    pub event: String,
    pub timestamp: u64,
    pub data: serde_json::Value,
}

pub fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
