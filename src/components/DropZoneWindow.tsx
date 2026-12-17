import React, { useEffect, useState } from "react";
import { CheckCircle2, UploadCloud } from "lucide-react";
import { tauriApi } from "../services/tauriApi";

export const DropZoneWindow: React.FC = () => {
  const [dragging, setDragging] = useState(false);
  const [status, setStatus] = useState<string>("Drop files or folders here");
  const [queuedCount, setQueuedCount] = useState(0);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void tauriApi
      .onFileDragDrop({
        onEnter: () => setDragging(true),
        onLeave: () => setDragging(false),
        onDrop: (paths) => {
          setDragging(false);
          if (!paths.length) return;
          void tauriApi
            .queueFiles(paths)
            .then((added) => {
              setQueuedCount((prev) => prev + added.length);
              setStatus(`Queued ${added.length} item${added.length === 1 ? "" : "s"}`);
            })
            .catch((err) => {
              setStatus(err instanceof Error ? err.message : String(err));
            });
        },
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => {
      unlisten?.();
    };
  }, []);

  const handleBrowse = async () => {
    const paths = await tauriApi.pickFiles();
    if (!paths.length) return;
    const added = await tauriApi.queueFiles(paths);
    setQueuedCount((prev) => prev + added.length);
    setStatus(`Queued ${added.length} item${added.length === 1 ? "" : "s"}`);
  };

  return (
    <div className="flex h-screen w-screen flex-col items-center justify-center bg-surface p-4 text-center text-ink">
      <button
        type="button"
        onClick={() => void handleBrowse()}
        className={`flex h-full w-full flex-col items-center justify-center gap-2 rounded-2xl border-2 border-dashed p-4 transition-colors ${
          dragging
            ? "border-accent bg-accent-soft/50"
            : "border-border bg-surface-elevated hover:border-accent/50"
        }`}
      >
        {queuedCount > 0 && !dragging ? (
          <CheckCircle2 className="h-8 w-8 text-emerald-500" />
        ) : (
          <UploadCloud className="h-8 w-8 text-accent" />
        )}
        <p className="text-sm font-semibold text-ink">AmrolDrop Quick Drop</p>
        <p className="text-xs text-ink-muted">{status}</p>
        {queuedCount > 0 && (
          <span className="rounded-full bg-accent-soft px-2.5 py-0.5 text-[11px] font-medium text-accent">
            {queuedCount} queued this session
          </span>
        )}
      </button>
    </div>
  );
};
