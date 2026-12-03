import React from "react";
import type { LifecycleState } from "../types/droplink";
import { LIFECYCLE_META } from "../utils/format";

interface LifecycleBadgeProps {
  state: LifecycleState;
  compact?: boolean;
}

const TONE_STYLES: Record<string, { pill: string; dot: string }> = {
  neutral: {
    pill: "bg-surface-subtle text-ink-muted border-border",
    dot: "bg-ink-subtle",
  },
  info: {
    pill: "bg-accent-soft text-accent border-accent/20",
    dot: "bg-accent",
  },
  success: {
    pill: "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300 border-emerald-500/25",
    dot: "bg-emerald-500",
  },
  warning: {
    pill: "bg-amber-500/10 text-amber-700 dark:text-amber-300 border-amber-500/25",
    dot: "bg-amber-500",
  },
  danger: {
    pill: "bg-rose-500/10 text-rose-700 dark:text-rose-300 border-rose-500/25",
    dot: "bg-rose-500",
  },
};

export const LifecycleBadge: React.FC<LifecycleBadgeProps> = ({ state, compact = false }) => {
  const meta = LIFECYCLE_META[state] ?? LIFECYCLE_META.disconnected;
  const styles = TONE_STYLES[meta.tone];

  return (
    <div
      className={`inline-flex items-center gap-2 rounded-full border px-3 py-1 text-xs font-medium transition-colors ${styles.pill}`}
      title={meta.description}
      data-testid="lifecycle-badge"
      data-lifecycle={state}
    >
      <span className="relative flex h-2 w-2">
        {meta.pulse && (
          <span
            className={`absolute inline-flex h-full w-full animate-ping rounded-full opacity-60 ${styles.dot}`}
          />
        )}
        <span className={`relative inline-flex h-2 w-2 rounded-full ${styles.dot}`} />
      </span>
      <span>{meta.label}</span>
      {!compact && (
        <span className="hidden text-[11px] opacity-75 md:inline">· {meta.description}</span>
      )}
    </div>
  );
};
