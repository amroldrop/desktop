import React, { useMemo, useState } from "react";
import {
  Archive,
  ArrowDownLeft,
  ArrowUp,
  ArrowUpRight,
  CheckCircle2,
  File,
  FileCode2,
  FileText,
  FolderOpen,
  FolderUp,
  Image as ImageIcon,
  Music,
  Pause,
  Play,
  RotateCcw,
  Search,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  Upload,
  Video,
  X,
} from "lucide-react";
import type { TransferDto } from "../types/droplink";
import { SpeedChart } from "./SpeedChart";
import {
  calculateProgressPercent,
  formatBytes,
  formatEta,
  formatSpeed,
  getFileCategory,
  getSha256Label,
} from "../utils/format";

interface TransferPanelProps {
  transfers: TransferDto[];
  isDraggingFiles: boolean;
  isConnected: boolean;
  busyAction: string | null;
  speedLimitMbPerSec?: number;
  onSelectFiles: () => void;
  onSelectFolder?: () => void;
  onCancelTransfer: (transferId: string) => void;
  onPauseTransfer?: (transferId: string) => void;
  onResumeTransfer?: (transferId: string) => void;
  onPrioritizeTransfer?: (transferId: string) => void;
  onRetryTransfer: (transferId: string) => void;
  onRemoveTransfer: (transferId: string) => void;
  onClearCompleted: () => void;
  onOpenFileLocation: (path: string) => void;
}

function renderCategoryIcon(filename: string) {
  const category = getFileCategory(filename);
  const cls = "h-4 w-4";
  switch (category) {
    case "image":
      return <ImageIcon className={cls} />;
    case "video":
      return <Video className={cls} />;
    case "audio":
      return <Music className={cls} />;
    case "document":
      return <FileText className={cls} />;
    case "archive":
      return <Archive className={cls} />;
    case "code":
      return <FileCode2 className={cls} />;
    default:
      return <File className={cls} />;
  }
}

export const TransferPanel: React.FC<TransferPanelProps> = ({
  transfers,
  isDraggingFiles,
  isConnected,
  busyAction,
  speedLimitMbPerSec = 0,
  onSelectFiles,
  onSelectFolder,
  onCancelTransfer,
  onPauseTransfer,
  onResumeTransfer,
  onPrioritizeTransfer,
  onRetryTransfer,
  onRemoveTransfer,
  onClearCompleted,
  onOpenFileLocation,
}) => {
  const [searchQuery, setSearchQuery] = useState("");
  const trimmedQuery = searchQuery.trim().toLowerCase();

  const filteredTransfers = useMemo(() => {
    if (!trimmedQuery) return transfers;
    return transfers.filter(
      (t) =>
        t.fileName.toLowerCase().includes(trimmedQuery) ||
        (t.relativePath?.toLowerCase().includes(trimmedQuery) ?? false),
    );
  }, [transfers, trimmedQuery]);

  const activeTransfers = filteredTransfers.filter(
    (t) =>
      t.status === "transferring" ||
      t.status === "pending" ||
      t.status === "paused",
  );
  const recentTransfers = filteredTransfers.filter(
    (t) =>
      t.status !== "transferring" &&
      t.status !== "pending" &&
      t.status !== "paused",
  );

  return (
    <section className="rounded-2xl border border-border bg-surface-elevated p-5 shadow-soft">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold text-ink">Transfers</h2>
          <p className="text-xs text-ink-muted">
            {isConnected
              ? "Drag files or folders into AmrolDrop to send to Android."
              : "Queue files or folders now, or connect your Android device to begin."}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {recentTransfers.length > 0 && (
            <button
              type="button"
              onClick={onClearCompleted}
              disabled={busyAction === "clearCompleted"}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink-muted transition-colors hover:bg-surface-subtle hover:text-ink disabled:opacity-50"
            >
              <Trash2 className="h-3.5 w-3.5" />
              <span>Clear history</span>
            </button>
          )}

          {onSelectFolder && (
            <button
              type="button"
              onClick={onSelectFolder}
              disabled={busyAction === "pickFolder" || busyAction === "queueFiles"}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle disabled:opacity-50"
            >
              <FolderUp className="h-3.5 w-3.5 text-ink-muted" />
              <span>Send Folder</span>
            </button>
          )}

          <button
            type="button"
            onClick={onSelectFiles}
            disabled={busyAction === "pickFiles" || busyAction === "queueFiles"}
            className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3.5 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-50"
          >
            <Upload className="h-3.5 w-3.5" />
            <span>Select Files</span>
          </button>
        </div>
      </div>

      {transfers.length > 0 && (
        <div className="relative mt-3">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle" />
          <input
            type="search"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="Search transfer history by file or folder name…"
            className="w-full rounded-lg border border-border bg-surface py-1.5 pl-8 pr-3 text-xs text-ink placeholder:text-ink-subtle focus:border-accent focus:outline-none"
          />
        </div>
      )}

      <div className="mt-3">
        <SpeedChart
          currentBytesPerSec={transfers
            .filter((t) => t.status === "transferring")
            .reduce((acc, t) => acc + (t.speedBytesPerSec || 0), 0)}
          speedLimitMbPerSec={speedLimitMbPerSec}
          hasActiveTransfers={transfers.some((t) => t.status === "transferring")}
        />
      </div>

      {/* Drag and Drop Area */}
      <div
        onClick={onSelectFiles}
        role="button"
        tabIndex={0}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            onSelectFiles();
          }
        }}
        data-testid="dropzone"
        className={`mt-4 flex cursor-pointer flex-col items-center justify-center rounded-xl border-2 border-dashed px-6 py-7 text-center transition-colors ${
          isDraggingFiles
            ? "border-accent bg-accent-soft/70"
            : "border-border bg-surface/70 hover:border-accent/50 hover:bg-surface-subtle/60"
        }`}
      >
        <div
          className={`flex h-10 w-10 items-center justify-center rounded-xl transition-colors ${
            isDraggingFiles ? "bg-accent text-white" : "bg-surface-subtle text-ink-muted"
          }`}
        >
          <Upload className="h-5 w-5" />
        </div>
        <p className="mt-2.5 text-sm font-medium text-ink">
          {isDraggingFiles ? "Drop files to send" : "Drop files here to send to Android"}
        </p>
        <p className="mt-0.5 text-xs text-ink-muted">
          Supports large multi-GB files with streamed SHA-256 verification
        </p>
      </div>

      {/* Active + Recent Queue */}
      {transfers.length === 0 ? (
        <div className="mt-5 rounded-xl border border-border/70 bg-surface/50 px-4 py-6 text-center text-xs text-ink-muted">
          No active or recent transfers yet.
        </div>
      ) : (
        <div className="mt-5 space-y-4">
          {activeTransfers.length > 0 && (
            <div className="space-y-2">
              <h3 className="text-xs font-medium uppercase tracking-wider text-ink-subtle">
                Active ({activeTransfers.length})
              </h3>
              <div className="space-y-2">
                {activeTransfers.map((item) => (
                  <TransferRow
                    key={item.transferId}
                    item={item}
                    busyAction={busyAction}
                    onCancel={onCancelTransfer}
                    onPause={onPauseTransfer}
                    onResume={onResumeTransfer}
                    onPrioritize={onPrioritizeTransfer}
                    onRetry={onRetryTransfer}
                    onRemove={onRemoveTransfer}
                    onOpenLocation={onOpenFileLocation}
                  />
                ))}
              </div>
            </div>
          )}

          {recentTransfers.length > 0 && (
            <div className="space-y-2">
              <h3 className="text-xs font-medium uppercase tracking-wider text-ink-subtle">
                Recent ({recentTransfers.length})
              </h3>
              <div className="space-y-2">
                {recentTransfers.map((item) => (
                  <TransferRow
                    key={item.transferId}
                    item={item}
                    busyAction={busyAction}
                    onCancel={onCancelTransfer}
                    onPause={onPauseTransfer}
                    onResume={onResumeTransfer}
                    onPrioritize={onPrioritizeTransfer}
                    onRetry={onRetryTransfer}
                    onRemove={onRemoveTransfer}
                    onOpenLocation={onOpenFileLocation}
                  />
                ))}
              </div>
            </div>
          )}
        </div>
      )}
    </section>
  );
};

interface TransferRowProps {
  item: TransferDto;
  busyAction: string | null;
  onCancel: (id: string) => void;
  onPause?: (id: string) => void;
  onResume?: (id: string) => void;
  onPrioritize?: (id: string) => void;
  onRetry: (id: string) => void;
  onRemove: (id: string) => void;
  onOpenLocation: (path: string) => void;
}

const TransferRow: React.FC<TransferRowProps> = ({
  item,
  busyAction,
  onCancel,
  onPause,
  onResume,
  onPrioritize,
  onRetry,
  onRemove,
  onOpenLocation,
}) => {
  const pct = calculateProgressPercent(item.bytesTransferred, item.fileSize);
  const sha = getSha256Label(item);
  const isActive =
    item.status === "transferring" ||
    item.status === "pending" ||
    item.status === "paused";
  const isPaused = item.status === "paused";
  const isCompleted = item.status === "completed";
  const isFailed = item.status === "failed";
  const isCancelled = item.status === "cancelled";

  return (
    <div
      className="rounded-xl border border-border bg-surface p-3.5 transition-colors"
      data-testid={`transfer-row-${item.transferId}`}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 items-start gap-3">
          <div className="mt-0.5 flex h-9 w-9 shrink-0 items-center justify-center rounded-lg border border-border bg-surface-elevated text-ink-muted">
            {renderCategoryIcon(item.fileName)}
          </div>

          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <p className="truncate text-sm font-medium text-ink" title={item.fileName}>
                {item.fileName}
              </p>

              <span
                className={`inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium ${
                  item.direction === "send"
                    ? "bg-accent-soft text-accent"
                    : "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                }`}
              >
                {item.direction === "send" ? (
                  <>
                    <ArrowUpRight className="h-3 w-3" />
                    Sending
                  </>
                ) : (
                  <>
                    <ArrowDownLeft className="h-3 w-3" />
                    Receiving
                  </>
                )}
              </span>
            </div>

            <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-ink-muted">
              <span>
                {isActive
                  ? `${formatBytes(item.bytesTransferred)} / ${formatBytes(item.fileSize)}`
                  : formatBytes(item.fileSize)}
              </span>

              {item.status === "transferring" && (
                <>
                  <span className="font-mono">{formatSpeed(item.speedBytesPerSec)}</span>
                  <span>ETA {formatEta(item.etaSeconds)}</span>
                </>
              )}

              {item.relativePath && (
                <span className="rounded bg-surface-subtle px-1.5 py-0.5 font-mono text-[10px] text-ink-muted">
                  {item.relativePath}
                </span>
              )}
              {item.status === "pending" && <span>Queued…</span>}
              {isPaused && (
                <span className="text-amber-600 dark:text-amber-400">Paused</span>
              )}

              {isCompleted && (
                <span className="inline-flex items-center gap-1 text-emerald-600 dark:text-emerald-400">
                  <CheckCircle2 className="h-3.5 w-3.5" />
                  Completed
                </span>
              )}

              {isCancelled && <span className="text-ink-subtle">Cancelled</span>}

              {isFailed && (
                <span className="text-rose-600 dark:text-rose-400">
                  {item.errorMessage || "Transfer failed"}
                </span>
              )}

              {/* SHA-256 verification status */}
              <span
                className={`inline-flex items-center gap-1 ${
                  sha.tone === "verified"
                    ? "text-emerald-600 dark:text-emerald-400"
                    : sha.tone === "failed"
                      ? "text-rose-600 dark:text-rose-400"
                      : "text-ink-subtle"
                }`}
                title={item.sha256 ?? undefined}
              >
                {sha.tone === "verified" ? (
                  <ShieldCheck className="h-3.5 w-3.5" />
                ) : sha.tone === "failed" ? (
                  <ShieldAlert className="h-3.5 w-3.5" />
                ) : null}
                <span>{sha.label}</span>
              </span>
            </div>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {item.status === "pending" && onPrioritize && (
            <button
              type="button"
              onClick={() => onPrioritize(item.transferId)}
              disabled={busyAction === `prioritize:${item.transferId}`}
              className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-elevated px-2 py-1 text-xs font-medium text-ink-muted transition-colors hover:bg-surface-subtle hover:text-ink"
              title="Move to front of queue"
            >
              <ArrowUp className="h-3.5 w-3.5" />
            </button>
          )}

          {(item.status === "transferring" || item.status === "pending") && onPause && (
            <button
              type="button"
              onClick={() => onPause(item.transferId)}
              disabled={busyAction === `pause:${item.transferId}`}
              className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-elevated px-2.5 py-1 text-xs font-medium text-ink-muted transition-colors hover:bg-surface-subtle hover:text-ink"
              title="Pause transfer"
            >
              <Pause className="h-3.5 w-3.5" />
              <span>Pause</span>
            </button>
          )}

          {isPaused && onResume && (
            <button
              type="button"
              onClick={() => onResume(item.transferId)}
              disabled={busyAction === `resume:${item.transferId}`}
              className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-elevated px-2.5 py-1 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle"
              title="Resume transfer"
            >
              <Play className="h-3.5 w-3.5" />
              <span>Resume</span>
            </button>
          )}

          {isActive && (
            <button
              type="button"
              onClick={() => onCancel(item.transferId)}
              disabled={busyAction === `cancel:${item.transferId}`}
              className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-elevated px-2.5 py-1 text-xs font-medium text-ink-muted transition-colors hover:bg-surface-subtle hover:text-ink"
              title="Cancel transfer"
            >
              <X className="h-3.5 w-3.5" />
              <span>Cancel</span>
            </button>
          )}

          {(isFailed || isCancelled) && (
            <button
              type="button"
              onClick={() => onRetry(item.transferId)}
              disabled={busyAction === `retry:${item.transferId}`}
              className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-elevated px-2.5 py-1 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle"
              title="Retry transfer"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              <span>Retry</span>
            </button>
          )}

          {isCompleted && item.localPath && (
            <button
              type="button"
              onClick={() => onOpenLocation(item.localPath!)}
              className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface-elevated px-2.5 py-1 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle"
              title="Open file location"
            >
              <FolderOpen className="h-3.5 w-3.5 text-ink-muted" />
              <span>Show</span>
            </button>
          )}

          {!isActive && (
            <button
              type="button"
              onClick={() => onRemove(item.transferId)}
              aria-label={`Remove ${item.fileName}`}
              className="inline-flex h-7 w-7 items-center justify-center rounded-lg text-ink-subtle transition-colors hover:bg-surface-subtle hover:text-ink"
              title="Remove from list"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>

      {isActive && (
        <div className="mt-2.5 flex items-center gap-2.5">
          <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-surface-subtle">
            <div
              className="h-full rounded-full bg-accent transition-all duration-200"
              style={{ width: `${pct}%` }}
            />
          </div>
          <span className="w-11 text-right font-mono text-[11px] text-ink-muted">{pct}%</span>
        </div>
      )}
    </div>
  );
};
