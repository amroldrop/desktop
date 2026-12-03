import React, { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  Play,
  RefreshCw,
  Server,
  ShieldCheck,
  Square,
  Wifi,
} from "lucide-react";
import type { HotspotStatus, NetworkDiagnostics, ServerStatus } from "../types/droplink";

interface ConnectionStripProps {
  hotspot: HotspotStatus;
  network: NetworkDiagnostics;
  server: ServerStatus;
  busyAction: string | null;
  onStartHotspot: () => void;
  onOpenHotspotSettings: () => void;
  onStartServer: () => void;
  onStopServer: () => void;
  onRefreshDiagnostics: () => void;
  onAllowFirewall?: () => void;
}

export const ConnectionStrip: React.FC<ConnectionStripProps> = ({
  hotspot,
  network,
  server,
  busyAction,
  onStartHotspot,
  onOpenHotspotSettings,
  onStartServer,
  onStopServer,
  onRefreshDiagnostics,
  onAllowFirewall,
}) => {
  const [showGuidance, setShowGuidance] = useState(false);

  const hotspotActive = hotspot.isEnabled || hotspot.state === "active";
  const firewallOk = network.firewallStatus === "ok";
  const firewallBlocked = network.firewallStatus === "blocked" || network.firewallStatus === "warning";

  const hasHints =
    hotspot.manualInstructions.length > 0 || network.reachabilityHints.length > 0 || firewallBlocked;

  return (
    <section className="rounded-2xl border border-border bg-surface-elevated p-4 shadow-soft">
      <div className="grid gap-4 md:grid-cols-2">
        {/* Windows Mobile Hotspot Card */}
        <div className="flex flex-col justify-between gap-3 rounded-xl border border-border bg-surface p-3.5">
          <div className="flex items-start justify-between gap-3">
            <div className="flex items-start gap-2.5">
              <div
                className={`mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg ${
                  hotspotActive
                    ? "bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
                    : "bg-surface-subtle text-ink-muted"
                }`}
              >
                <Wifi className="h-4 w-4" />
              </div>
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <h2 className="text-sm font-medium text-ink">Windows Mobile Hotspot</h2>
                  <span
                    className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ${
                      hotspotActive
                        ? "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                        : hotspot.state === "error" || hotspot.state === "unavailable"
                          ? "bg-amber-500/10 text-amber-700 dark:text-amber-300"
                          : "bg-surface-subtle text-ink-muted"
                    }`}
                  >
                    {hotspotActive ? "Active" : hotspot.state === "starting" ? "Starting…" : "Off"}
                  </span>
                </div>
                <p className="mt-0.5 text-xs text-ink-muted">{hotspot.message}</p>
                {hotspot.ssid && (
                  <p className="mt-1 font-mono text-[11px] text-ink-muted">
                    SSID: <span className="font-medium text-ink">{hotspot.ssid}</span>
                    {hotspot.clientCount !== null && ` · ${hotspot.clientCount} client(s)`}
                  </p>
                )}
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {!hotspotActive && hotspot.canStartProgrammatically && (
              <button
                type="button"
                onClick={onStartHotspot}
                disabled={busyAction === "startHotspot"}
                className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                <span>{busyAction === "startHotspot" ? "Starting…" : "Start Hotspot"}</span>
              </button>
            )}

            <button
              type="button"
              onClick={onOpenHotspotSettings}
              disabled={busyAction === "openHotspotSettings"}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface-elevated px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle"
            >
              <ExternalLink className="h-3.5 w-3.5 text-ink-muted" />
              <span>Windows Hotspot Settings</span>
            </button>

            {hasHints && (
              <button
                type="button"
                onClick={() => setShowGuidance((v) => !v)}
                className="ml-auto inline-flex items-center gap-1 text-xs font-medium text-ink-muted hover:text-ink"
              >
                <span>{showGuidance ? "Hide help" : "Setup & firewall help"}</span>
                {showGuidance ? (
                  <ChevronUp className="h-3.5 w-3.5" />
                ) : (
                  <ChevronDown className="h-3.5 w-3.5" />
                )}
              </button>
            )}
          </div>
        </div>

        {/* Local HTTPS Server Card */}
        <div className="flex flex-col justify-between gap-3 rounded-xl border border-border bg-surface p-3.5">
          <div className="flex items-start justify-between gap-3">
            <div className="flex items-start gap-2.5">
              <div
                className={`mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg ${
                  server.running
                    ? "bg-accent-soft text-accent"
                    : "bg-surface-subtle text-ink-muted"
                }`}
              >
                <Server className="h-4 w-4" />
              </div>
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <h2 className="text-sm font-medium text-ink">Local HTTPS Server</h2>
                  <span
                    className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ${
                      server.running
                        ? "bg-accent-soft text-accent"
                        : "bg-surface-subtle text-ink-muted"
                    }`}
                  >
                    {server.running ? "Listening" : "Stopped"}
                  </span>
                </div>

                <p className="mt-0.5 font-mono text-xs text-ink-muted">
                  {server.running && server.host
                    ? `https://${server.host}:${server.port}`
                    : network.selectedHost
                      ? `Ready on ${network.selectedHost}:${server.port}`
                      : `Port ${server.port} (waiting for network interface)`}
                </p>

                <div className="mt-1 flex items-center gap-1.5 text-[11px]">
                  {firewallOk ? (
                    <span className="inline-flex items-center gap-1 text-emerald-600 dark:text-emerald-400">
                      <ShieldCheck className="h-3.5 w-3.5" />
                      {network.firewallMessage}
                    </span>
                  ) : firewallBlocked ? (
                    <span className="inline-flex items-center gap-1 text-amber-600 dark:text-amber-400">
                      <AlertTriangle className="h-3.5 w-3.5" />
                      {network.firewallMessage}
                    </span>
                  ) : (
                    <span className="inline-flex items-center gap-1 text-ink-muted">
                      <CheckCircle2 className="h-3.5 w-3.5" />
                      {network.firewallMessage}
                    </span>
                  )}
                </div>
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {server.running ? (
              <button
                type="button"
                onClick={onStopServer}
                disabled={busyAction === "stopServer"}
                className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface-elevated px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle disabled:opacity-50"
              >
                <Square className="h-3 w-3" />
                <span>{busyAction === "stopServer" ? "Stopping…" : "Stop Server"}</span>
              </button>
            ) : (
              <button
                type="button"
                onClick={onStartServer}
                disabled={busyAction === "startServer"}
                className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                <span>{busyAction === "startServer" ? "Starting…" : "Start Server"}</span>
              </button>
            )}

            <button
              type="button"
              onClick={onRefreshDiagnostics}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface-elevated px-3 py-1.5 text-xs font-medium text-ink-muted transition-colors hover:bg-surface-subtle hover:text-ink"
              title="Refresh network and hotspot status"
            >
              <RefreshCw className="h-3.5 w-3.5" />
              <span>Refresh</span>
            </button>

            {firewallBlocked && onAllowFirewall && (
              <button
                type="button"
                onClick={onAllowFirewall}
                disabled={busyAction === "allowFirewall"}
                className="inline-flex items-center gap-1.5 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-1.5 text-xs font-medium text-amber-700 transition-colors hover:bg-amber-500/20 disabled:opacity-50 dark:text-amber-300"
                title="Add an inbound Windows Defender Firewall rule for DropLink (prompts for Admin UAC)"
              >
                <ShieldCheck className="h-3.5 w-3.5" />
                <span>{busyAction === "allowFirewall" ? "Configuring…" : "Allow in Firewall"}</span>
              </button>
            )}
          </div>
        </div>
      </div>

      {showGuidance && (
        <div className="mt-3 rounded-xl border border-border bg-surface p-3.5 text-xs text-ink-muted">
          <div className="grid gap-4 md:grid-cols-2">
            <div>
              <h3 className="font-medium text-ink">Hotspot Setup</h3>
              <ul className="mt-1.5 list-disc space-y-1 pl-4">
                {hotspot.manualInstructions.length > 0 ? (
                  hotspot.manualInstructions.map((step, i) => <li key={i}>{step}</li>)
                ) : (
                  <li>Enable Mobile Hotspot in Windows Settings and connect your Android phone.</li>
                )}
              </ul>
            </div>

            <div>
              <h3 className="font-medium text-ink">Network & Firewall Diagnostics</h3>
              {network.interfaces.length > 0 && (
                <p className="mt-1 font-mono text-[11px]">
                  Detected adapters:{" "}
                  {network.interfaces.map((iface) => `${iface.name} (${iface.ipv4})`).join(", ")}
                </p>
              )}
              <ul className="mt-1.5 list-disc space-y-1 pl-4">
                {network.reachabilityHints.length > 0 ? (
                  network.reachabilityHints.map((hint, i) => <li key={i}>{hint}</li>)
                ) : (
                  <li>
                    Ensure Windows Defender Firewall allows DropLink on Private/Local networks for
                    port {server.port}.
                  </li>
                )}
              </ul>
            </div>
          </div>
        </div>
      )}
    </section>
  );
};
