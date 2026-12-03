import React from "react";
import { QrCode, ShieldCheck, Smartphone, Trash2, Unplug } from "lucide-react";
import type { ServerStatus, TrustedDeviceInfo } from "../types/droplink";
import { formatFingerprintShort, formatRelativeTime } from "../utils/format";

interface ConnectedDeviceCardProps {
  device: TrustedDeviceInfo;
  server: ServerStatus;
  busyAction: string | null;
  showQr: boolean;
  onToggleQr: () => void;
  onDisconnect: () => void;
  onRevoke: (deviceId: string) => void;
}

export const ConnectedDeviceCard: React.FC<ConnectedDeviceCardProps> = ({
  device,
  server,
  busyAction,
  showQr,
  onToggleQr,
  onDisconnect,
  onRevoke,
}) => {
  return (
    <section
      className="rounded-2xl border border-border bg-surface-elevated p-5 shadow-soft transition-all"
      data-testid="connected-device-card"
    >
      <div className="flex flex-col justify-between gap-4 sm:flex-row sm:items-center">
        <div className="flex items-start gap-3.5">
          <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl bg-emerald-500/10 text-emerald-600 dark:text-emerald-400">
            <Smartphone className="h-6 w-6" />
          </div>
          <div>
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-base font-semibold text-ink">{device.deviceName}</h2>
              <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/10 px-2.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300">
                <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                {device.isConnected ? "Connected" : "Paired"}
              </span>
              <span className="rounded-md border border-border bg-surface px-1.5 py-0.5 text-[11px] uppercase text-ink-muted">
                {device.platform}
              </span>
            </div>

            <div className="mt-1 flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-ink-muted">
              <span>Last active {formatRelativeTime(device.lastSeenAt)}</span>
              {server.host && (
                <span className="font-mono">
                  {server.host}:{server.port}
                </span>
              )}
              {server.fingerprint && (
                <span className="inline-flex items-center gap-1 font-mono" title={server.fingerprint}>
                  <ShieldCheck className="h-3.5 w-3.5 text-emerald-500" />
                  {formatFingerprintShort(server.fingerprint)}
                </span>
              )}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onToggleQr}
            className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle"
          >
            <QrCode className="h-3.5 w-3.5 text-ink-muted" />
            <span>{showQr ? "Hide QR" : "Show QR Code"}</span>
          </button>

          <button
            type="button"
            onClick={onDisconnect}
            disabled={busyAction === "disconnectDevice"}
            className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle disabled:opacity-50"
          >
            <Unplug className="h-3.5 w-3.5 text-ink-muted" />
            <span>Disconnect</span>
          </button>

          <button
            type="button"
            onClick={() => onRevoke(device.deviceId)}
            disabled={busyAction === `revoke:${device.deviceId}`}
            className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/25 bg-rose-500/5 px-3 py-1.5 text-xs font-medium text-rose-600 transition-colors hover:bg-rose-500/10 disabled:opacity-50 dark:text-rose-400"
          >
            <Trash2 className="h-3.5 w-3.5" />
            <span>Revoke</span>
          </button>
        </div>
      </div>
    </section>
  );
};
