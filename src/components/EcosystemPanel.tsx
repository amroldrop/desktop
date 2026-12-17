import React, { useState } from "react";
import {
  Check,
  Clipboard,
  Download,
  Globe,
  Link2,
  RefreshCw,
  Send,
} from "lucide-react";
import type {
  ClipboardEntry,
  SharedLinkEntry,
  WebReceiverStatus,
} from "../types/droplink";

interface EcosystemPanelProps {
  clipboardEnabled: boolean;
  clipboard: ClipboardEntry | null;
  sharedLinks: SharedLinkEntry[];
  webReceiver: WebReceiverStatus;
  busyAction: string | null;
  onSyncClipboard: (text?: string) => Promise<ClipboardEntry | null>;
  onApplyClipboard: () => Promise<void>;
  onShareLink: (url: string, title?: string) => Promise<SharedLinkEntry | null>;
  onRegenerateWebPin: () => Promise<WebReceiverStatus | null>;
  onExportDiagnostics: () => Promise<string | null>;
}

export const EcosystemPanel: React.FC<EcosystemPanelProps> = ({
  clipboardEnabled,
  clipboard,
  sharedLinks,
  webReceiver,
  busyAction,
  onSyncClipboard,
  onApplyClipboard,
  onShareLink,
  onRegenerateWebPin,
  onExportDiagnostics,
}) => {
  const [linkUrl, setLinkUrl] = useState("");
  const [diagCopied, setDiagCopied] = useState(false);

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

  return (
    <section className="grid gap-4 md:grid-cols-2">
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
              ? "Manually push Windows clipboard text or copy text sent from Android."
              : "Enable Clipboard Sync in Settings to share text between devices."}
          </p>

          {clipboard && clipboardEnabled && (
            <div className="mt-2.5 rounded-lg border border-border bg-surface p-2.5 text-xs">
              <div className="flex items-center justify-between text-[11px] text-ink-subtle">
                <span>From {clipboard.sourceDevice}</span>
                <button
                  type="button"
                  onClick={() => void onApplyClipboard()}
                  className="font-medium text-accent hover:underline"
                >
                  Copy to Windows
                </button>
              </div>
              <p className="mt-1 line-clamp-2 break-all font-mono text-[11px] text-ink">
                {clipboard.text}
              </p>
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
            <button
              type="button"
              onClick={() => void onSyncClipboard()}
              disabled={busyAction === "syncClipboard"}
              className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle disabled:opacity-50"
            >
              <Clipboard className="h-3.5 w-3.5 text-ink-muted" />
              <span>Send Current Clipboard to Phone</span>
            </button>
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

      {/* Web Receiver & Diagnostics Export */}
      <div className="flex flex-col justify-between gap-3 rounded-2xl border border-border bg-surface-elevated p-4 shadow-soft">
        <div>
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Globe className="h-4 w-4 text-accent" />
              <h2 className="text-sm font-semibold text-ink">Web Receiver &amp; Diagnostics</h2>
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
    </section>
  );
};
