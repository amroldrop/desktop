import React, { useState } from "react";
import {
  Check,
  Clipboard,
  Download,
  FolderSync,
  Globe,
  Image as ImageIcon,
  Link2,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Send,
  Trash2,
  UploadCloud,
} from "lucide-react";
import { tauriApi } from "../services/tauriApi";
import type {
  ClipboardEntry,
  FolderSyncRule,
  SharedLinkEntry,
  WebReceiverStatus,
} from "../types/droplink";

interface EcosystemPanelProps {
  clipboardEnabled: boolean;
  clipboardImageEnabled?: boolean;
  clipboard: ClipboardEntry | null;
  sharedLinks: SharedLinkEntry[];
  webReceiver: WebReceiverStatus;
  syncRules?: FolderSyncRule[];
  busyAction: string | null;
  onSyncClipboard: (text?: string, preferImage?: boolean) => Promise<ClipboardEntry | null>;
  onApplyClipboard: () => Promise<void>;
  onShareLink: (url: string, title?: string) => Promise<SharedLinkEntry | null>;
  onRegenerateWebPin: () => Promise<WebReceiverStatus | null>;
  onExportDiagnostics: () => Promise<string | null>;
  onAddSyncRule?: (localDir: string, remoteLabel: string) => Promise<FolderSyncRule[] | null>;
  onToggleSyncRule?: (ruleId: string, paused: boolean) => Promise<FolderSyncRule[] | null>;
  onRemoveSyncRule?: (ruleId: string) => Promise<FolderSyncRule[] | null>;
  onTriggerSyncRule?: (ruleId: string) => Promise<FolderSyncRule | null>;
  onOpenDropZone?: () => Promise<void>;
}

export const EcosystemPanel: React.FC<EcosystemPanelProps> = ({
  clipboardEnabled,
  clipboardImageEnabled = false,
  clipboard,
  sharedLinks,
  webReceiver,
  syncRules = [],
  busyAction,
  onSyncClipboard,
  onApplyClipboard,
  onShareLink,
  onRegenerateWebPin,
  onExportDiagnostics,
  onAddSyncRule,
  onToggleSyncRule,
  onRemoveSyncRule,
  onTriggerSyncRule,
  onOpenDropZone,
}) => {
  const [linkUrl, setLinkUrl] = useState("");
  const [diagCopied, setDiagCopied] = useState(false);
  const [remoteFolderLabel, setRemoteFolderLabel] = useState("DCIM/Camera");
  const [localSyncDir, setLocalSyncDir] = useState("");

  const handleShareLink = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!linkUrl.trim()) return;
    const res = await onShareLink(linkUrl.trim());
    if (res) {
      setLinkUrl("");
    }
  };

  const handleExportDiagnostics = async () => {
    const report = await onExportDiagnostics();
    if (!report) return;
    try {
      await navigator.clipboard.writeText(report);
      setDiagCopied(true);
      window.setTimeout(() => setDiagCopied(false), 1800);
    } catch {
      const blob = new Blob([report], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "amroldrop-diagnostics.json";
      a.click();
      URL.revokeObjectURL(url);
    }
  };

  const handlePickSyncDir = async () => {
    try {
      const picked = await tauriApi.pickDestinationFolder(localSyncDir || undefined);
      if (picked) setLocalSyncDir(picked);
    } catch {
      // Cancelled
    }
  };

  const handleAddRule = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!onAddSyncRule || !remoteFolderLabel.trim() || !localSyncDir.trim()) return;
    const res = await onAddSyncRule(localSyncDir.trim(), remoteFolderLabel.trim());
    if (res) {
      setLocalSyncDir("");
    }
  };

  return (
    <section className="space-y-4">
      <div className="grid gap-4 md:grid-cols-2">
        {/* Clipboard & Link Sync */}
        <div className="flex flex-col justify-between gap-3 rounded-2xl border border-border bg-surface-elevated p-4 shadow-soft">
          <div>
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Clipboard className="h-4 w-4 text-accent" />
                <h2 className="text-sm font-semibold text-ink">Clipboard &amp; Links</h2>
              </div>
              <span
                className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${
                  clipboardEnabled
                    ? "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                    : "bg-surface-subtle text-ink-muted"
                }`}
              >
                {clipboardEnabled ? "Clipboard Enabled" : "Clipboard Off"}
              </span>
            </div>

            <p className="mt-1 text-xs text-ink-muted">
              {clipboardEnabled
                ? "Push Windows text or screenshots to Android, or apply received clipboard items."
                : "Enable Clipboard Sync in Settings to share text or images between devices."}
            </p>

            {clipboard && clipboardEnabled && (
              <div className="mt-2.5 rounded-lg border border-border bg-surface p-2.5 text-xs">
                <div className="flex items-center justify-between text-[11px] text-ink-subtle">
                  <span>
                    From {clipboard.sourceDevice}
                    {clipboard.contentType === "image" ? " (Image)" : ""}
                  </span>
                  <button
                    type="button"
                    onClick={() => void onApplyClipboard()}
                    className="font-medium text-accent hover:underline"
                  >
                    Copy to Windows
                  </button>
                </div>
                {clipboard.contentType === "image" && clipboard.imageBase64 ? (
                  <img
                    src={`data:${clipboard.mimeType || "image/png"};base64,${clipboard.imageBase64}`}
                    alt="Synced clipboard preview"
                    className="mt-1.5 max-h-24 rounded border border-border object-contain"
                  />
                ) : (
                  <p className="mt-1 line-clamp-2 break-all font-mono text-[11px] text-ink">
                    {clipboard.text}
                  </p>
                )}
              </div>
            )}

            {sharedLinks.length > 0 && (
              <div className="mt-2.5 space-y-1">
                {sharedLinks.slice(0, 2).map((link) => (
                  <a
                    key={link.linkId}
                    href={link.url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="flex items-center gap-1.5 truncate rounded-md border border-border/70 bg-surface px-2.5 py-1 text-[11px] text-accent hover:underline"
                  >
                    <Link2 className="h-3 w-3 shrink-0" />
                    <span className="truncate">{link.title || link.url}</span>
                  </a>
                ))}
              </div>
            )}
          </div>

          <div className="space-y-2">
            {clipboardEnabled && (
              <div className="flex gap-1.5">
                <button
                  type="button"
                  onClick={() => void onSyncClipboard(undefined, false)}
                  disabled={busyAction === "syncClipboard"}
                  className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle disabled:opacity-50"
                >
                  <Clipboard className="h-3.5 w-3.5 text-ink-muted" />
                  <span>Send Clipboard</span>
                </button>
                {clipboardImageEnabled && (
                  <button
                    type="button"
                    onClick={() => void onSyncClipboard(undefined, true)}
                    disabled={busyAction === "syncClipboard"}
                    className="inline-flex items-center justify-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle disabled:opacity-50"
                  >
                    <ImageIcon className="h-3.5 w-3.5 text-ink-muted" />
                    <span>Send Image</span>
                  </button>
                )}
              </div>
            )}

            <form onSubmit={(e) => void handleShareLink(e)} className="flex gap-1.5">
              <input
                type="url"
                value={linkUrl}
                onChange={(e) => setLinkUrl(e.target.value)}
                placeholder="https://… share link with Android"
                className="min-w-0 flex-1 rounded-lg border border-border bg-surface px-2.5 py-1.5 text-xs text-ink placeholder:text-ink-subtle focus:border-accent focus:outline-none"
              />
              <button
                type="submit"
                disabled={!linkUrl.trim() || busyAction === "shareLink"}
                className="inline-flex items-center gap-1 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent-hover disabled:opacity-50"
              >
                <Send className="h-3 w-3" />
                <span>Send</span>
              </button>
            </form>
          </div>
        </div>

        {/* Web Receiver, Quick Drop & Diagnostics Export */}
        <div className="flex flex-col justify-between gap-3 rounded-2xl border border-border bg-surface-elevated p-4 shadow-soft">
          <div>
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Globe className="h-4 w-4 text-accent" />
                <h2 className="text-sm font-semibold text-ink">Web Receiver &amp; Tools</h2>
              </div>
              <span
                className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${
                  webReceiver.enabled
                    ? "bg-accent-soft text-accent"
                    : "bg-surface-subtle text-ink-muted"
                }`}
              >
                {webReceiver.enabled ? "PIN Active" : "Disabled"}
              </span>
            </div>

            <p className="mt-1 text-xs text-ink-muted">
              {webReceiver.enabled
                ? "Allow any local browser on your hotspot to send files using the session PIN."
                : "Enable Web Receiver in Settings for browser uploads without installing the app."}
            </p>

            {webReceiver.enabled && webReceiver.url && (
              <div className="mt-2.5 rounded-lg border border-border bg-surface p-2.5 font-mono text-[11px]">
                <p className="truncate text-ink">{webReceiver.url}</p>
                {webReceiver.pin && (
                  <p className="mt-1 text-ink-muted">
                    Session PIN: <span className="font-semibold text-ink">{webReceiver.pin}</span>
                  </p>
                )}
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {onOpenDropZone && (
              <button
                type="button"
                onClick={() => void onOpenDropZone()}
                className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle"
              >
                <UploadCloud className="h-3.5 w-3.5 text-accent" />
                <span>Quick Drop Zone</span>
              </button>
            )}

            {webReceiver.enabled && (
              <button
                type="button"
                onClick={() => void onRegenerateWebPin()}
                disabled={busyAction === "regenWebPin"}
                className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle"
              >
                <RefreshCw className="h-3.5 w-3.5 text-ink-muted" />
                <span>Rotate PIN</span>
              </button>
            )}

            <button
              type="button"
              onClick={() => void handleExportDiagnostics()}
              disabled={busyAction === "exportDiagnostics"}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle"
            >
              {diagCopied ? (
                <>
                  <Check className="h-3.5 w-3.5 text-emerald-500" />
                  <span>Diagnostics Copied</span>
                </>
              ) : (
                <>
                  <Download className="h-3.5 w-3.5 text-ink-muted" />
                  <span>Export Diagnostics</span>
                </>
              )}
            </button>
          </div>
        </div>
      </div>

      {/* Automated Folder Sync Rules */}
      {onAddSyncRule && (
        <div className="rounded-2xl border border-border bg-surface-elevated p-4 shadow-soft">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <FolderSync className="h-4 w-4 text-accent" />
              <h2 className="text-sm font-semibold text-ink">Automated Folder Sync</h2>
            </div>
            <span className="text-[11px] text-ink-muted">
              One-way Android → Windows backup over local Wi-Fi
            </span>
          </div>

          <form onSubmit={(e) => void handleAddRule(e)} className="mt-3 grid gap-2 sm:grid-cols-3">
            <input
              type="text"
              value={remoteFolderLabel}
              onChange={(e) => setRemoteFolderLabel(e.target.value)}
              placeholder="Android folder (e.g. DCIM/Camera)"
              className="rounded-lg border border-border bg-surface px-2.5 py-1.5 text-xs text-ink placeholder:text-ink-subtle focus:border-accent focus:outline-none"
            />
            <div className="flex gap-1.5">
              <input
                type="text"
                value={localSyncDir}
                onChange={(e) => setLocalSyncDir(e.target.value)}
                placeholder="Windows target folder…"
                className="min-w-0 flex-1 rounded-lg border border-border bg-surface px-2.5 py-1.5 font-mono text-xs text-ink placeholder:text-ink-subtle focus:border-accent focus:outline-none"
              />
              <button
                type="button"
                onClick={() => void handlePickSyncDir()}
                className="rounded-lg border border-border bg-surface px-2.5 py-1.5 text-xs font-medium text-ink hover:bg-surface-subtle"
              >
                Browse
              </button>
            </div>
            <button
              type="submit"
              disabled={!remoteFolderLabel.trim() || !localSyncDir.trim() || busyAction === "addSyncRule"}
              className="inline-flex items-center justify-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent-hover disabled:opacity-50"
            >
              <Plus className="h-3.5 w-3.5" />
              <span>Add Sync Rule</span>
            </button>
          </form>

          {syncRules.length > 0 && (
            <div className="mt-3 space-y-2">
              {syncRules.map((rule) => (
                <div
                  key={rule.ruleId}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border bg-surface px-3 py-2 text-xs"
                >
                  <div className="min-w-0">
                    <p className="font-medium text-ink">
                      {rule.remoteLabel}{" "}
                      <span className="font-normal text-ink-muted">→ {rule.localDir}</span>
                    </p>
                    <p className="text-[11px] text-ink-subtle">
                      {rule.paused ? "Paused" : "Active"} • {rule.filesSynced ?? 0} synced
                      {rule.lastError ? ` • Error: ${rule.lastError}` : ""}
                    </p>
                  </div>
                  <div className="flex items-center gap-1.5">
                    {onTriggerSyncRule && !rule.paused && (
                      <button
                        type="button"
                        onClick={() => void onTriggerSyncRule(rule.ruleId)}
                        className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-elevated px-2 py-1 text-[11px] font-medium text-ink hover:bg-surface-subtle"
                      >
                        <RefreshCw className="h-3 w-3" />
                        <span>Sync Now</span>
                      </button>
                    )}
                    {onToggleSyncRule && (
                      <button
                        type="button"
                        onClick={() => void onToggleSyncRule(rule.ruleId, !rule.paused)}
                        className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-elevated px-2 py-1 text-[11px] font-medium text-ink hover:bg-surface-subtle"
                      >
                        {rule.paused ? <Play className="h-3 w-3" /> : <Pause className="h-3 w-3" />}
                        <span>{rule.paused ? "Resume" : "Pause"}</span>
                      </button>
                    )}
                    {onRemoveSyncRule && (
                      <button
                        type="button"
                        onClick={() => void onRemoveSyncRule(rule.ruleId)}
                        aria-label={`Remove sync rule ${rule.remoteLabel}`}
                        className="inline-flex items-center rounded-lg border border-border bg-surface-elevated p-1 text-ink-muted hover:text-rose-500"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </section>
  );
};
