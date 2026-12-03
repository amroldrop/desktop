export type LifecycleState =
  | "disconnected"
  | "hotspot_starting"
  | "hotspot_ready"
  | "server_starting"
  | "waiting_for_pairing"
  | "pairing"
  | "connected"
  | "transferring"
  | "connection_lost"
  | "reconnecting"
  | "session_expired";

export type ThemeMode = "light" | "dark" | "system";

export type HotspotRuntimeState =
  | "unavailable"
  | "off"
  | "starting"
  | "active"
  | "stopping"
  | "error";

export interface HotspotStatus {
  state: HotspotRuntimeState;
  isAvailable: boolean;
  isEnabled: boolean;
  canStartProgrammatically: boolean;
  ssid: string | null;
  passphrase: string | null;
  maxClientCount: number | null;
  clientCount: number | null;
  tetheringOperationalState: string;
  capabilityStatus: string;
  message: string;
  manualInstructions: string[];
}

export interface NetworkInterfaceInfo {
  name: string;
  description?: string | null;
  adapterType?: string;
  ipv4: string;
  prefixLength?: number;
  isHotspotLikely?: boolean;
  isHotspot?: boolean;
  isWifi?: boolean;
  isUp?: boolean;
}

export type FirewallStatusKind = "ok" | "warning" | "blocked" | "unknown";

export interface NetworkDiagnostics {
  interfaces: NetworkInterfaceInfo[];
  selectedHost: string | null;
  portBindable: boolean;
  firewallStatus: FirewallStatusKind;
  firewallMessage: string;
  reachabilityHints: string[];
}

export interface ServerStatus {
  running: boolean;
  host: string | null;
  port: number;
  fingerprint: string | null;
  startedAt: number | null;
  error: string | null;
}

export interface PairingSessionInfo {
  sessionId: string;
  token: string;
  host: string;
  port: number;
  fingerprint: string;
  deviceName: string;
  expiresAt: number;
  qrPayloadJson: string;
  qrSvg: string;
  qrSvgDataUri: string;
}

export interface TrustedDeviceInfo {
  deviceId: string;
  deviceName: string;
  platform: string;
  pairedAt: number;
  lastSeenAt: number;
  isConnected: boolean;
}

export type TransferDirection = "send" | "receive";

export type TransferStatus =
  | "pending"
  | "transferring"
  | "completed"
  | "failed"
  | "cancelled";

export interface TransferDto {
  transferId: string;
  fileName: string;
  fileSize: number;
  bytesTransferred: number;
  mimeType: string | null;
  direction: TransferDirection;
  status: TransferStatus;
  sha256: string | null;
  sha256Verified: boolean;
  speedBytesPerSec: number;
  etaSeconds: number | null;
  supportsRange: boolean;
  localPath: string | null;
  errorMessage: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface AppSettings {
  destinationDir: string;
  maxFileSizeBytes: number;
  port: number;
  deviceName: string;
  theme: ThemeMode;
}

export interface AppStateSnapshot {
  lifecycleState: LifecycleState;
  hotspot: HotspotStatus;
  network: NetworkDiagnostics;
  server: ServerStatus;
  session: PairingSessionInfo | null;
  connectedDevice: TrustedDeviceInfo | null;
  trustedDevices: TrustedDeviceInfo[];
  transfers: TransferDto[];
  settings: AppSettings;
}

export interface StateChangedEvent {
  lifecycleState: LifecycleState;
}

export interface DeviceDisconnectedEvent {
  deviceId: string;
  reason: string;
}

export interface ServerErrorEvent {
  code: string;
  message: string;
}
