import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppSettings,
  AppStateSnapshot,
  ClipboardEntry,
  DeviceDisconnectedEvent,
  FolderSyncRule,
  HotspotStatus,
  NetworkDiagnostics,
  PairingSessionInfo,
  ServerErrorEvent,
  ServerStatus,
  SharedLinkEntry,
  StateChangedEvent,
  TransferDto,
  TrustedDeviceInfo,
  WebReceiverStatus,
} from "../types/droplink";

export const TAURI_EVENTS = {
  STATE_CHANGED: "droplink://state-changed",
  HOTSPOT_UPDATED: "droplink://hotspot-updated",
  SESSION_UPDATED: "droplink://session-updated",
  DEVICE_CONNECTED: "droplink://device-connected",
  DEVICE_DISCONNECTED: "droplink://device-disconnected",
  TRANSFER_UPDATED: "droplink://transfer-updated",
  SERVER_ERROR: "droplink://server-error",
  CLIPBOARD_UPDATED: "droplink://clipboard-updated",
  LINK_SHARED: "droplink://link-shared",
  SYNC_RULES_UPDATED: "droplink://sync-rules-updated",
} as const;

export function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  );
}

export const tauriApi = {
  getAppState(): Promise<AppStateSnapshot> {
    return invoke<AppStateSnapshot>("get_app_state");
  },

  getHotspotStatus(): Promise<HotspotStatus> {
    return invoke<HotspotStatus>("get_hotspot_status");
  },

  startHotspot(): Promise<HotspotStatus> {
    return invoke<HotspotStatus>("start_hotspot");
  },

  openHotspotSettings(): Promise<void> {
    return invoke<void>("open_hotspot_settings");
  },

  getNetworkDiagnostics(): Promise<NetworkDiagnostics> {
    return invoke<NetworkDiagnostics>("get_network_diagnostics");
  },

  allowFirewallPort(): Promise<NetworkDiagnostics> {
    return invoke<NetworkDiagnostics>("allow_firewall_port");
  },

  startServer(): Promise<ServerStatus> {
    return invoke<ServerStatus>("start_server");
  },

  stopServer(): Promise<ServerStatus> {
    return invoke<ServerStatus>("stop_server");
  },

  regeneratePairingSession(): Promise<PairingSessionInfo> {
    return invoke<PairingSessionInfo>("regenerate_pairing_session");
  },

  getTrustedDevices(): Promise<TrustedDeviceInfo[]> {
    return invoke<TrustedDeviceInfo[]>("get_trusted_devices");
  },

  revokeDevice(deviceId: string): Promise<void> {
    return invoke<void>("revoke_device", { deviceId });
  },

  disconnectCurrentDevice(): Promise<void> {
    return invoke<void>("disconnect_current_device");
  },

  queueFiles(paths: string[]): Promise<TransferDto[]> {
    return invoke<TransferDto[]>("queue_files", { paths });
  },

  getTransfers(): Promise<TransferDto[]> {
    return invoke<TransferDto[]>("get_transfers");
  },

  cancelTransfer(transferId: string): Promise<TransferDto> {
    return invoke<TransferDto>("cancel_transfer", { transferId });
  },

  retryTransfer(transferId: string): Promise<TransferDto> {
    return invoke<TransferDto>("retry_transfer", { transferId });
  },

  pauseTransfer(transferId: string): Promise<TransferDto> {
    return invoke<TransferDto>("pause_transfer", { transferId });
  },

  resumeTransfer(transferId: string): Promise<TransferDto> {
    return invoke<TransferDto>("resume_transfer", { transferId });
  },

  prioritizeTransfer(transferId: string): Promise<TransferDto> {
    return invoke<TransferDto>("prioritize_transfer", { transferId });
  },

  removeTransfer(transferId: string): Promise<void> {
    return invoke<void>("remove_transfer", { transferId });
  },

  clearCompletedTransfers(): Promise<void> {
    return invoke<void>("clear_completed_transfers");
  },

  getSettings(): Promise<AppSettings> {
    return invoke<AppSettings>("get_settings");
  },

  updateSettings(settings: AppSettings): Promise<AppSettings> {
    return invoke<AppSettings>("update_settings", { settings });
  },

  openFileLocation(path: string): Promise<void> {
    return invoke<void>("open_file_location", { path });
  },

  syncClipboardToDevices(text?: string, preferImage?: boolean): Promise<ClipboardEntry> {
    return invoke<ClipboardEntry>("sync_clipboard_to_devices", {
      text: text ?? null,
      preferImage: preferImage ?? false,
    });
  },

  applyReceivedClipboard(): Promise<void> {
    return invoke<void>("apply_received_clipboard");
  },

  shareLinkToDevices(url: string, title?: string): Promise<SharedLinkEntry> {
    return invoke<SharedLinkEntry>("share_link_to_devices", { url, title: title ?? null });
  },

  regenerateWebReceiverPin(): Promise<WebReceiverStatus> {
    return invoke<WebReceiverStatus>("regenerate_web_receiver_pin");
  },

  saveSyncRules(rules: FolderSyncRule[]): Promise<FolderSyncRule[]> {
    return invoke<FolderSyncRule[]>("save_sync_rules", { rules });
  },

  addSyncRule(localDir: string, remoteLabel: string, direction?: string): Promise<FolderSyncRule[]> {
    return invoke<FolderSyncRule[]>("add_sync_rule", {
      localDir,
      remoteLabel,
      direction: direction ?? "android_to_windows",
    });
  },

  toggleSyncRule(ruleId: string, paused: boolean): Promise<FolderSyncRule[]> {
    return invoke<FolderSyncRule[]>("toggle_sync_rule", { ruleId, paused });
  },

  removeSyncRule(ruleId: string): Promise<FolderSyncRule[]> {
    return invoke<FolderSyncRule[]>("remove_sync_rule", { ruleId });
  },

  triggerSyncRule(ruleId: string): Promise<FolderSyncRule> {
    return invoke<FolderSyncRule>("trigger_sync_rule", { ruleId });
  },

  openDropZone(): Promise<void> {
    return invoke<void>("open_drop_zone");
  },

  exportDiagnosticsReport(): Promise<string> {
    return invoke<string>("export_diagnostics_report");
  },

  async pickFiles(): Promise<string[]> {
    const selected = await open({
      multiple: true,
      directory: false,
      title: "Select files to send to Android",
    });
    if (!selected) return [];
    return Array.isArray(selected) ? selected : [selected];
  },

  async pickFolder(): Promise<string[]> {
    const selected = await open({
      multiple: false,
      directory: true,
      title: "Select folder to send to Android",
    });
    if (!selected) return [];
    return Array.isArray(selected) ? selected : [selected];
  },

  async pickDestinationFolder(defaultPath?: string): Promise<string | null> {
    const selected = await open({
      multiple: false,
      directory: true,
      defaultPath: defaultPath || undefined,
      title: "Select AmrolDrop download folder",
    });
    if (!selected) return null;
    return Array.isArray(selected) ? (selected[0] ?? null) : selected;
  },

  onStateChanged(handler: (payload: StateChangedEvent) => void): Promise<UnlistenFn> {
    return listen<StateChangedEvent>(TAURI_EVENTS.STATE_CHANGED, (e) => handler(e.payload));
  },

  onHotspotUpdated(handler: (payload: HotspotStatus) => void): Promise<UnlistenFn> {
    return listen<HotspotStatus>(TAURI_EVENTS.HOTSPOT_UPDATED, (e) => handler(e.payload));
  },

  onSessionUpdated(handler: (payload: PairingSessionInfo | null) => void): Promise<UnlistenFn> {
    return listen<PairingSessionInfo | null>(TAURI_EVENTS.SESSION_UPDATED, (e) => handler(e.payload));
  },

  onDeviceConnected(handler: (payload: TrustedDeviceInfo) => void): Promise<UnlistenFn> {
    return listen<TrustedDeviceInfo>(TAURI_EVENTS.DEVICE_CONNECTED, (e) => handler(e.payload));
  },

  onDeviceDisconnected(handler: (payload: DeviceDisconnectedEvent) => void): Promise<UnlistenFn> {
    return listen<DeviceDisconnectedEvent>(TAURI_EVENTS.DEVICE_DISCONNECTED, (e) =>
      handler(e.payload),
    );
  },

  onTransferUpdated(handler: (payload: TransferDto) => void): Promise<UnlistenFn> {
    return listen<TransferDto>(TAURI_EVENTS.TRANSFER_UPDATED, (e) => handler(e.payload));
  },

  onServerError(handler: (payload: ServerErrorEvent) => void): Promise<UnlistenFn> {
    return listen<ServerErrorEvent>(TAURI_EVENTS.SERVER_ERROR, (e) => handler(e.payload));
  },

  onClipboardUpdated(handler: (payload: ClipboardEntry) => void): Promise<UnlistenFn> {
    return listen<ClipboardEntry>(TAURI_EVENTS.CLIPBOARD_UPDATED, (e) => handler(e.payload));
  },

  onSyncRulesUpdated(handler: (payload: FolderSyncRule[]) => void): Promise<UnlistenFn> {
    return listen<FolderSyncRule[]>(TAURI_EVENTS.SYNC_RULES_UPDATED, (e) => handler(e.payload));
  },

  onLinkShared(handler: (payload: SharedLinkEntry) => void): Promise<UnlistenFn> {
    return listen<SharedLinkEntry>(TAURI_EVENTS.LINK_SHARED, (e) => handler(e.payload));
  },

  async onFileDragDrop(handlers: {
    onEnter?: () => void;
    onLeave?: () => void;
    onDrop: (paths: string[]) => void;
  }): Promise<UnlistenFn> {
    const webview = getCurrentWebview();
    return webview.onDragDropEvent((event) => {
      const payload = event.payload;
      if (payload.type === "enter" || payload.type === "over") {
        handlers.onEnter?.();
      } else if (payload.type === "leave") {
        handlers.onLeave?.();
      } else if (payload.type === "drop") {
        handlers.onLeave?.();
        if (payload.paths.length > 0) {
          handlers.onDrop(payload.paths);
        }
      }
    });
  },
};
