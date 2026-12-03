import React from "react";
import { Moon, Settings, Sun } from "lucide-react";
import type { LifecycleState } from "../types/droplink";
import { DropLinkLogo } from "./DropLinkLogo";
import { LifecycleBadge } from "./LifecycleBadge";

interface HeaderProps {
  lifecycleState: LifecycleState;
  deviceName: string;
  resolvedTheme: "light" | "dark";
  onToggleTheme: () => void;
  onOpenSettings: () => void;
}

export const Header: React.FC<HeaderProps> = ({
  lifecycleState,
  deviceName,
  resolvedTheme,
  onToggleTheme,
  onOpenSettings,
}) => {
  return (
    <header className="sticky top-0 z-20 border-b border-border bg-surface-elevated/90 backdrop-blur-md">
      <div className="mx-auto flex max-w-5xl items-center justify-between gap-4 px-5 py-3.5">
        <div className="flex items-center gap-3">
          <DropLinkLogo className="h-9 w-9 shrink-0" />
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <h1 className="text-base font-semibold tracking-tight text-ink">AmrolDrop</h1>
              <span className="hidden rounded-md border border-border bg-surface-subtle px-1.5 py-0.5 text-[11px] font-medium text-ink-muted sm:inline-block">
                {deviceName}
              </span>
            </div>
            <p className="text-xs text-ink-muted">Offline encrypted local transfer</p>
          </div>
        </div>

        <div className="flex items-center gap-2.5">
          <LifecycleBadge state={lifecycleState} compact />

          <button
            type="button"
            onClick={onToggleTheme}
            aria-label={resolvedTheme === "dark" ? "Switch to light theme" : "Switch to dark theme"}
            title={resolvedTheme === "dark" ? "Light theme" : "Dark theme"}
            className="inline-flex h-9 w-9 items-center justify-center rounded-lg border border-border bg-surface-elevated text-ink-muted transition-colors hover:bg-surface-subtle hover:text-ink"
          >
            {resolvedTheme === "dark" ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
          </button>

          <button
            type="button"
            onClick={onOpenSettings}
            aria-label="Open settings"
            className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-border bg-surface-elevated px-3 text-xs font-medium text-ink transition-colors hover:bg-surface-subtle"
          >
            <Settings className="h-3.5 w-3.5 text-ink-muted" />
            <span>Settings</span>
          </button>
        </div>
      </div>
    </header>
  );
};
