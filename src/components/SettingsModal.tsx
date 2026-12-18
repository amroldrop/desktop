import React, { useEffect, useState } from "react";
import { FolderOpen, Laptop, Monitor, Moon, Smartphone, Sun, Trash2, X } from "lucide-react";
import { tauriApi } from "../services/tauriApi";
import type {
  AppSettings,
  CollisionPolicy,
  ThemeMode,
  TrustedDeviceInfo,
} from "../types/droplink";
import {
  formatRelativeTime,
  validateDeviceName,
  validateMaxFileSizeMb,
  validatePort,
} from "../utils/format";

interface SettingsModalProps {
  open: boolean;
  settings: AppSettings;
  trustedDevices: TrustedDeviceInfo[];
  theme: ThemeMode;
  busyAction: string | null;
  availableUpdate?: { version: string; install: () => Promise<void> } | null;
  onCheckForUpdates?: () => Promise<string>;
  onClose: () => void;
  onSaveSettings: (next: AppSettings) => Promise<boolean>;
  onRevokeDevice: (deviceId: string) => Promise<void>;
  onChangeTheme: (theme: ThemeMode) => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  open,
  settings,
  trustedDevices,
  theme,
  busyAction,
  availableUpdate,
  onCheckForUpdates,
  onClose,
  onSaveSettings,
  onRevokeDevice,
  onChangeTheme,
}) => {
  const [updateStatus, setUpdateStatus] = useState<string | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [destinationDir, setDestinationDir] = useState(settings.destinationDir);
  const [maxFileSizeMb, setMaxFileSizeMb] = useState(
    Math.max(1, Math.round(settings.maxFileSizeBytes / (1024 * 1024))),
  );
  const [port, setPort] = useState(settings.port);
  const [deviceName, setDeviceName] = useState(settings.deviceName);
  const [selectedTheme, setSelectedTheme] = useState<ThemeMode>(theme);
  const [clipboardSyncEnabled, setClipboardSyncEnabled] = useState(
    Boolean(settings.clipboardSyncEnabled),
  );
  const [clipboardImageSyncEnabled, setClipboardImageSyncEnabled] = useState(
    Boolean(settings.clipboardImageSyncEnabled),
  );
  const [clipboardMaxImageMb, setClipboardMaxImageMb] = useState(
    Math.max(1, Math.round((settings.clipboardMaxImageBytes ?? 10 * 1024 * 1024) / (1024 * 1024))),
  );
  const [notificationsEnabled, setNotificationsEnabled] = useState(
    settings.notificationsEnabled !== false,
  );
  const [webReceiverEnabled, setWebReceiverEnabled] = useState(
    Boolean(settings.webReceiverEnabled),
  );
  const [collisionPolicy, setCollisionPolicy] = useState<CollisionPolicy>(
    settings.collisionPolicy ?? "rename",
  );
  const [speedLimitMbPerSec, setSpeedLimitMbPerSec] = useState<number>(
    settings.speedLimitMbPerSec ?? 0,
  );
  const [contextMenuEnabled, setContextMenuEnabled] = useState<boolean>(
    Boolean(settings.contextMenuEnabled),
  );
  const [validationError, setValidationError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setDestinationDir(settings.destinationDir);
    setMaxFileSizeMb(Math.max(1, Math.round(settings.maxFileSizeBytes / (1024 * 1024))));
    setPort(settings.port);
    setDeviceName(settings.deviceName);
    setSelectedTheme(theme);
    setClipboardSyncEnabled(Boolean(settings.clipboardSyncEnabled));
    setClipboardImageSyncEnabled(Boolean(settings.clipboardImageSyncEnabled));
    setClipboardMaxImageMb(
      Math.max(1, Math.round((settings.clipboardMaxImageBytes ?? 10 * 1024 * 1024) / (1024 * 1024))),
    );
    setNotificationsEnabled(settings.notificationsEnabled !== false);
    setWebReceiverEnabled(Boolean(settings.webReceiverEnabled));
    setCollisionPolicy(settings.collisionPolicy ?? "rename");
    setSpeedLimitMbPerSec(settings.speedLimitMbPerSec ?? 0);
    setContextMenuEnabled(Boolean(settings.contextMenuEnabled));
    setValidationError(null);
  }, [open, settings, theme]);

  if (!open) return null;

  const handleBrowseFolder = async () => {
    try {
      const picked = await tauriApi.pickDestinationFolder(destinationDir);
      if (picked) {
        setDestinationDir(picked);
      }
    } catch {
      // Cancelled or unavailable outside Tauri
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();

    const nameErr = validateDeviceName(deviceName);
    if (nameErr) {
      setValidationError(nameErr);
      return;
    }

    const portErr = validatePort(Number(port));
    if (portErr) {
      setValidationError(portErr);
      return;
    }

    const sizeErr = validateMaxFileSizeMb(Number(maxFileSizeMb));
    if (sizeErr) {
      setValidationError(sizeErr);
      return;
    }

    if (!destinationDir.trim()) {
      setValidationError("Destination folder cannot be empty.");
      return;
    }

    setValidationError(null);
    onChangeTheme(selectedTheme);

    const saved = await onSaveSettings({
      destinationDir: destinationDir.trim(),
      maxFileSizeBytes: Math.round(Number(maxFileSizeMb) * 1024 * 1024),
      port: Number(port),
      deviceName: deviceName.trim(),
      theme: selectedTheme,
      clipboardSyncEnabled,
      clipboardImageSyncEnabled,
      clipboardMaxImageBytes: Math.max(1, Math.round(Number(clipboardMaxImageMb))) * 1024 * 1024,
      notificationsEnabled,
      webReceiverEnabled,
      collisionPolicy,
      speedLimitMbPerSec: Math.max(0, Number(speedLimitMbPerSec) || 0),
      contextMenuEnabled,
    });

    if (saved) {
      onClose();
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/45 p-4 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-modal-title"
      data-testid="settings-modal"
    >
      <div className="max-h-[90vh] w-full max-w-xl overflow-y-auto rounded-2xl border border-border bg-surface-elevated shadow-xl">
        <div className="flex items-center justify-between border-b border-border px-5 py-4">
          <h2 id="settings-modal-title" className="text-base font-semibold text-ink">
            AmrolDrop Settings
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close settings"
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg text-ink-muted hover:bg-surface-subtle hover:text-ink"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-5 p-5">
          {validationError && (
            <div className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2.5 text-xs text-rose-700 dark:text-rose-300">
              {validationError}
            </div>
          )}

          {/* Theme Selector */}
          <div>
            <label className="block text-xs font-medium text-ink">Appearance</label>
            <div className="mt-2 grid grid-cols-3 gap-2">
              {(
                [
                  { id: "light", label: "Light", Icon: Sun },
                  { id: "dark", label: "Dark", Icon: Moon },
                  { id: "system", label: "System", Icon: Monitor },
                ] as const
              ).map(({ id, label, Icon }) => {
                const active = selectedTheme === id;
                return (
                  <button
                    key={id}
                    type="button"
                    onClick={() => {
                      setSelectedTheme(id);
                      onChangeTheme(id);
                    }}
                    className={`flex items-center justify-center gap-2 rounded-xl border px-3 py-2 text-xs font-medium transition-colors ${
                      active
                        ? "border-accent bg-accent-soft text-accent"
                        : "border-border bg-surface text-ink-muted hover:bg-surface-subtle hover:text-ink"
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5" />
                    <span>{label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Destination Folder */}
          <div>
            <label htmlFor="destination-dir" className="block text-xs font-medium text-ink">
              Destination Folder
            </label>
            <p className="mt-0.5 text-[11px] text-ink-muted">
              Incoming files from Android are saved here.
            </p>
            <div className="mt-2 flex gap-2">
              <input
                id="destination-dir"
                type="text"
                value={destinationDir}
                onChange={(e) => setDestinationDir(e.target.value)}
                className="flex-1 rounded-xl border border-border bg-surface px-3 py-2 font-mono text-xs text-ink outline-none focus:border-accent"
              />
              <button
                type="button"
                onClick={handleBrowseFolder}
                className="inline-flex items-center gap-1.5 rounded-xl border border-border bg-surface px-3 py-2 text-xs font-medium text-ink hover:bg-surface-subtle"
              >
                <FolderOpen className="h-3.5 w-3.5 text-ink-muted" />
                <span>Browse</span>
              </button>
            </div>
          </div>

          {/* Device Name & Port & Max Size */}
          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              <label htmlFor="device-name" className="block text-xs font-medium text-ink">
                Laptop Display Name
              </label>
              <div className="relative mt-1.5">
                <Laptop className="pointer-events-none absolute left-3 top-2.5 h-3.5 w-3.5 text-ink-subtle" />
                <input
                  id="device-name"
                  type="text"
                  value={deviceName}
                  onChange={(e) => setDeviceName(e.target.value)}
                  className="w-full rounded-xl border border-border bg-surface py-2 pl-8 pr-3 text-xs text-ink outline-none focus:border-accent"
                />
              </div>
            </div>

            <div>
              <label htmlFor="server-port" className="block text-xs font-medium text-ink">
                HTTPS Server Port
              </label>
              <input
                id="server-port"
                type="number"
                min={1024}
                max={65535}
                value={port}
                onChange={(e) => setPort(Number(e.target.value))}
                className="mt-1.5 w-full rounded-xl border border-border bg-surface px-3 py-2 font-mono text-xs text-ink outline-none focus:border-accent"
              />
            </div>
          </div>

          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              <label htmlFor="max-file-size" className="block text-xs font-medium text-ink">
                Max File Size Limit (MB)
              </label>
              <input
                id="max-file-size"
                type="number"
                min={1}
                max={102400}
                value={maxFileSizeMb}
                onChange={(e) => setMaxFileSizeMb(Number(e.target.value))}
                className="mt-1.5 w-full rounded-xl border border-border bg-surface px-3 py-2 font-mono text-xs text-ink outline-none focus:border-accent"
              />
            </div>

            <div>
              <label htmlFor="collision-policy" className="block text-xs font-medium text-ink">
                Duplicate File Policy
              </label>
              <select
                id="collision-policy"
                value={collisionPolicy}
                onChange={(e) => setCollisionPolicy(e.target.value as CollisionPolicy)}
                className="mt-1.5 w-full rounded-xl border border-border bg-surface px-3 py-2 text-xs text-ink outline-none focus:border-accent"
              >
                <option value="rename">Rename (file (1).ext)</option>
                <option value="skip">Skip if SHA-256 matches</option>
                <option value="overwrite">Overwrite existing file</option>
              </select>
            </div>
          </div>

          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              <label htmlFor="speed-limit" className="block text-xs font-medium text-ink">
                Bandwidth Limit (MB/s, 0 = unlimited)
              </label>
              <input
                id="speed-limit"
                type="number"
                min={0}
                max={10000}
                step={0.5}
                value={speedLimitMbPerSec}
                onChange={(e) => setSpeedLimitMbPerSec(Number(e.target.value))}
                className="mt-1.5 w-full rounded-xl border border-border bg-surface px-3 py-2 font-mono text-xs text-ink outline-none focus:border-accent"
              />
            </div>

            <div>
              <label htmlFor="clipboard-max-img" className="block text-xs font-medium text-ink">
                Max Image Clipboard Size (MiB)
              </label>
              <input
                id="clipboard-max-img"
                type="number"
                min={1}
                max={50}
                value={clipboardMaxImageMb}
                onChange={(e) => setClipboardMaxImageMb(Number(e.target.value))}
                className="mt-1.5 w-full rounded-xl border border-border bg-surface px-3 py-2 font-mono text-xs text-ink outline-none focus:border-accent"
              />
            </div>
          </div>

          {/* Ecosystem & Privacy Controls */}
          <div className="space-y-2.5 border-t border-border pt-4">
            <h3 className="text-xs font-medium text-ink">Ecosystem &amp; Privacy</h3>
            <label className="flex items-center justify-between gap-3 rounded-xl border border-border bg-surface px-3 py-2 text-xs">
              <span className="text-ink">Enable Clipboard Sync (explicit opt-in)</span>
              <input
                type="checkbox"
                checked={clipboardSyncEnabled}
                onChange={(e) => setClipboardSyncEnabled(e.target.checked)}
              />
            </label>
            <label className="flex items-center justify-between gap-3 rounded-xl border border-border bg-surface px-3 py-2 text-xs">
              <span className="text-ink">Allow Image &amp; Screenshot Clipboard Sync</span>
              <input
                type="checkbox"
                disabled={!clipboardSyncEnabled}
                checked={clipboardImageSyncEnabled}
                onChange={(e) => setClipboardImageSyncEnabled(e.target.checked)}
              />
            </label>
            <label className="flex items-center justify-between gap-3 rounded-xl border border-border bg-surface px-3 py-2 text-xs">
              <span className="text-ink">Add &ldquo;Send with AmrolDrop&rdquo; to Windows Explorer Menu</span>
              <input
                type="checkbox"
                checked={contextMenuEnabled}
                onChange={(e) => setContextMenuEnabled(e.target.checked)}
              />
            </label>
            <label className="flex items-center justify-between gap-3 rounded-xl border border-border bg-surface px-3 py-2 text-xs">
              <span className="text-ink">Enable Browser Web Receiver (PIN-protected)</span>
              <input
                type="checkbox"
                checked={webReceiverEnabled}
                onChange={(e) => setWebReceiverEnabled(e.target.checked)}
              />
            </label>
            <label className="flex items-center justify-between gap-3 rounded-xl border border-border bg-surface px-3 py-2 text-xs">
              <span className="text-ink">Show Desktop Transfer Notifications</span>
              <input
                type="checkbox"
                checked={notificationsEnabled}
                onChange={(e) => setNotificationsEnabled(e.target.checked)}
              />
            </label>
          </div>

          {/* Trusted Devices */}
          <div className="border-t border-border pt-4">
            <h3 className="text-xs font-medium text-ink">
              Trusted Paired Devices ({trustedDevices.length})
            </h3>
            {trustedDevices.length === 0 ? (
              <p className="mt-2 rounded-xl border border-border bg-surface px-3 py-3 text-xs text-ink-muted">
                No paired devices saved yet.
              </p>
            ) : (
              <div className="mt-2 space-y-2">
                {trustedDevices.map((device) => (
                  <div
                    key={device.deviceId}
                    className="flex items-center justify-between gap-3 rounded-xl border border-border bg-surface px-3 py-2.5"
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <Smartphone className="h-4 w-4 shrink-0 text-ink-muted" />
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="truncate text-xs font-medium text-ink">
                            {device.deviceName}
                          </span>
                          {device.isConnected && (
                            <span className="rounded-full bg-emerald-500/10 px-1.5 py-0.5 text-[10px] font-medium text-emerald-600 dark:text-emerald-400">
                              Online
                            </span>
                          )}
                        </div>
                        <p className="text-[11px] text-ink-muted">
                          {device.platform} · Last seen {formatRelativeTime(device.lastSeenAt)}
                        </p>
                      </div>
                    </div>

                    <button
                      type="button"
                      onClick={() => void onRevokeDevice(device.deviceId)}
                      disabled={busyAction === `revoke:${device.deviceId}`}
                      className="inline-flex items-center gap-1 rounded-lg border border-rose-500/25 px-2.5 py-1 text-[11px] font-medium text-rose-600 hover:bg-rose-500/10 disabled:opacity-50 dark:text-rose-400"
                    >
                      <Trash2 className="h-3 w-3" />
                      <span>Revoke</span>
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>

          <div className="border-t border-border pt-4">
            <div className="flex items-center justify-between gap-3">
              <div>
                <h3 className="text-xs font-medium text-ink">Application Updates</h3>
                <p className="mt-0.5 text-[11px] text-ink-muted">
                  {availableUpdate
                    ? `Version v${availableUpdate.version} is ready to install.`
                    : updateStatus ?? "Check GitHub Releases for newer AmrolDrop Desktop builds."}
                </p>
              </div>
              {availableUpdate ? (
                <button
                  type="button"
                  onClick={() => void availableUpdate.install()}
                  className="rounded-xl bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent-hover"
                >
                  Update Now
                </button>
              ) : (
                onCheckForUpdates && (
                  <button
                    type="button"
                    disabled={checkingUpdate}
                    onClick={() => {
                      setCheckingUpdate(true);
                      void onCheckForUpdates()
                        .then((msg) => setUpdateStatus(msg))
                        .finally(() => setCheckingUpdate(false));
                    }}
                    className="rounded-xl border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink hover:bg-surface-subtle disabled:opacity-50"
                  >
                    {checkingUpdate ? "Checking…" : "Check for Updates"}
                  </button>
                )
              )}
            </div>
          </div>

          <div className="flex items-center justify-end gap-2 border-t border-border pt-4">
            <button
              type="button"
              onClick={onClose}
              className="rounded-xl border border-border bg-surface px-4 py-2 text-xs font-medium text-ink hover:bg-surface-subtle"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={busyAction === "saveSettings"}
              className="rounded-xl bg-accent px-4 py-2 text-xs font-medium text-white hover:bg-accent-hover disabled:opacity-50"
            >
              {busyAction === "saveSettings" ? "Saving…" : "Save Changes"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
