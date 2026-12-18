import React, { useEffect, useState } from "react";
import { AlertCircle, ArrowUpCircle, X } from "lucide-react";
import { check } from "@tauri-apps/plugin-updater";
import { isTauriRuntime } from "../services/tauriApi";
import { ConnectedDeviceCard } from "../components/ConnectedDeviceCard";
import { ConnectionStrip } from "../components/ConnectionStrip";
import { EcosystemPanel } from "../components/EcosystemPanel";
import { Header } from "../components/Header";
import { PairingHero } from "../components/PairingHero";
import { SettingsModal } from "../components/SettingsModal";
import { TransferPanel } from "../components/TransferPanel";
import { useDropLink } from "../hooks/useDropLink";
import { useTheme } from "../hooks/useTheme";

export const DashboardPage: React.FC = () => {
  const {
    state,
    loading,
    busyAction,
    errorBanner,
    dismissError,
    isDraggingFiles,
    refreshDiagnostics,
    allowFirewallPort,
    startHotspot,
    openHotspotSettings,
    startServer,
    stopServer,
    regenerateSession,
    disconnectDevice,
    revokeDevice,
    selectAndQueueFiles,
    selectAndQueueFolder,
    cancelTransfer,
    pauseTransfer,
    resumeTransfer,
    prioritizeTransfer,
    retryTransfer,
    removeTransfer,
    clearCompleted,
    openFileLocation,
    saveSettings,
    syncClipboard,
    applyReceivedClipboard,
    shareLink,
    regenerateWebReceiverPin,
    exportDiagnosticsReport,
    addSyncRule,
    toggleSyncRule,
    removeSyncRule,
    triggerSyncRule,
    openDropZone,
  } = useDropLink();

  const { theme, resolvedTheme, setTheme, toggleTheme } = useTheme(state?.settings.theme);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [showQrWhileConnected, setShowQrWhileConnected] = useState(false);
  const [availableUpdate, setAvailableUpdate] = useState<{ version: string; install: () => Promise<void> } | null>(null);
  const [installingUpdate, setInstallingUpdate] = useState(false);

  const checkForUpdates = async (): Promise<string> => {
    if (!isTauriRuntime()) {
      return "Update check is only available in the desktop app.";
    }
    try {
      const update = await check();
      if (update?.available) {
        setAvailableUpdate({
          version: update.version,
          install: async () => {
            setInstallingUpdate(true);
            try {
              await update.downloadAndInstall();
            } finally {
              setInstallingUpdate(false);
            }
          },
        });
        return `Update v${update.version} available.`;
      }
      return "You are on the latest version.";
    } catch {
      return "Unable to reach GitHub Releases (offline or no signed manifest).";
    }
  };

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    void check()
      .then((update) => {
        if (active && update?.available) {
          setAvailableUpdate({
            version: update.version,
            install: async () => {
              setInstallingUpdate(true);
              try {
                await update.downloadAndInstall();
              } finally {
                if (active) setInstallingUpdate(false);
              }
            },
          });
        }
      })
      .catch(() => {
        // Offline or updater pubkey not configured yet — stay silent.
      });
    return () => {
      active = false;
    };
  }, []);

  const isConnected =
    state?.connectedDevice !== null &&
    state?.connectedDevice !== undefined &&
    (state.lifecycleState === "connected" ||
      state.lifecycleState === "transferring" ||
      state.lifecycleState === "reconnecting");

  useEffect(() => {
    if (!isConnected) {
      setShowQrWhileConnected(false);
    }
  }, [isConnected]);

  if (loading || !state) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-surface text-sm text-ink-muted">
        Initializing AmrolDrop…
      </div>
    );
  }

  return (
    <div className="flex min-h-screen flex-col bg-surface text-ink">
      <Header
        lifecycleState={state.lifecycleState}
        deviceName={state.settings.deviceName}
        resolvedTheme={resolvedTheme}
        onToggleTheme={() => {
          toggleTheme();
        }}
        onOpenSettings={() => setSettingsOpen(true)}
      />

      <main className="mx-auto w-full max-w-5xl flex-1 space-y-5 px-5 py-6">
        {availableUpdate && (
          <div className="flex items-center justify-between gap-3 rounded-xl border border-accent/30 bg-accent-soft/60 px-4 py-2.5 text-xs text-ink">
            <div className="flex items-center gap-2">
              <ArrowUpCircle className="h-4 w-4 text-accent" />
              <span>
                AmrolDrop <strong>v{availableUpdate.version}</strong> is available.
              </span>
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                disabled={installingUpdate}
                onClick={() => void availableUpdate.install()}
                className="rounded-lg bg-accent px-2.5 py-1 text-[11px] font-medium text-white hover:bg-accent-hover disabled:opacity-50"
              >
                {installingUpdate ? "Installing…" : "Update Now"}
              </button>
              <button
                type="button"
                onClick={() => setAvailableUpdate(null)}
                aria-label="Dismiss update"
                className="rounded-md p-0.5 text-ink-muted hover:text-ink"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        )}

        {errorBanner && (
          <div
            role="alert"
            className="flex items-start justify-between gap-3 rounded-xl border border-rose-500/30 bg-rose-500/10 px-4 py-3 text-xs text-rose-700 dark:text-rose-300"
          >
            <div className="flex items-start gap-2">
              <AlertCircle className="mt-0.5 h-4 w-4 shrink-0" />
              <span>{errorBanner}</span>
            </div>
            <button
              type="button"
              onClick={dismissError}
              aria-label="Dismiss error"
              className="rounded-md p-0.5 hover:bg-rose-500/15"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}

        <ConnectionStrip
          hotspot={state.hotspot}
          network={state.network}
          server={state.server}
          busyAction={busyAction}
          onStartHotspot={() => void startHotspot()}
          onOpenHotspotSettings={() => void openHotspotSettings()}
          onStartServer={() => void startServer()}
          onStopServer={() => void stopServer()}
          onRefreshDiagnostics={() => void refreshDiagnostics()}
          onAllowFirewall={() => void allowFirewallPort()}
        />

        {isConnected && state.connectedDevice ? (
          <>
            <ConnectedDeviceCard
              device={state.connectedDevice}
              server={state.server}
              busyAction={busyAction}
              showQr={showQrWhileConnected}
              onToggleQr={() => setShowQrWhileConnected((prev) => !prev)}
              onDisconnect={() => void disconnectDevice()}
              onRevoke={(id) => void revokeDevice(id)}
            />

            {showQrWhileConnected && (
              <PairingHero
                session={state.session}
                server={state.server}
                lifecycleState={state.lifecycleState}
                busyAction={busyAction}
                onStartServer={() => void startServer()}
                onRegenerateSession={() => void regenerateSession()}
                onCloseQr={() => setShowQrWhileConnected(false)}
                isOverlayForConnected
              />
            )}
          </>
        ) : (
          <PairingHero
            session={state.session}
            server={state.server}
            lifecycleState={state.lifecycleState}
            busyAction={busyAction}
            onStartServer={() => void startServer()}
            onRegenerateSession={() => void regenerateSession()}
          />
        )}

        <TransferPanel
          transfers={state.transfers}
          isDraggingFiles={isDraggingFiles}
          isConnected={Boolean(isConnected)}
          busyAction={busyAction}
          speedLimitMbPerSec={state.settings.speedLimitMbPerSec ?? 0}
          onSelectFiles={() => void selectAndQueueFiles()}
          onSelectFolder={() => void selectAndQueueFolder()}
          onCancelTransfer={(id) => void cancelTransfer(id)}
          onPauseTransfer={(id) => void pauseTransfer(id)}
          onResumeTransfer={(id) => void resumeTransfer(id)}
          onPrioritizeTransfer={(id) => void prioritizeTransfer(id)}
          onRetryTransfer={(id) => void retryTransfer(id)}
          onRemoveTransfer={(id) => void removeTransfer(id)}
          onClearCompleted={() => void clearCompleted()}
          onOpenFileLocation={(path) => void openFileLocation(path)}
        />

        <EcosystemPanel
          clipboardEnabled={Boolean(state.settings.clipboardSyncEnabled)}
          clipboardImageEnabled={Boolean(state.settings.clipboardImageSyncEnabled)}
          clipboard={state.clipboard ?? null}
          sharedLinks={state.sharedLinks ?? []}
          webReceiver={
            state.webReceiver ?? { enabled: false, url: null, pin: null }
          }
          syncRules={state.syncRules ?? []}
          busyAction={busyAction}
          onSyncClipboard={syncClipboard}
          onApplyClipboard={applyReceivedClipboard}
          onShareLink={shareLink}
          onRegenerateWebPin={regenerateWebReceiverPin}
          onExportDiagnostics={exportDiagnosticsReport}
          onAddSyncRule={addSyncRule}
          onToggleSyncRule={toggleSyncRule}
          onRemoveSyncRule={removeSyncRule}
          onTriggerSyncRule={triggerSyncRule}
          onOpenDropZone={openDropZone}
        />
      </main>

      <SettingsModal
        open={settingsOpen}
        settings={state.settings}
        trustedDevices={state.trustedDevices}
        theme={theme}
        busyAction={busyAction}
        availableUpdate={availableUpdate}
        onCheckForUpdates={checkForUpdates}
        onClose={() => setSettingsOpen(false)}
        onSaveSettings={saveSettings}
        onRevokeDevice={revokeDevice}
        onChangeTheme={setTheme}
      />
    </div>
  );
};
