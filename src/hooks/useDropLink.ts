import { useCallback, useEffect, useRef, useState } from "react";
import { isTauriRuntime, tauriApi } from "../services/tauriApi";
import type {
  AppSettings,
  AppStateSnapshot,
  TransferDto,
} from "../types/droplink";

function upsertTransfer(list: TransferDto[], item: TransferDto): TransferDto[] {
  const index = list.findIndex((t) => t.transferId === item.transferId);
  if (index === -1) {
    return [item, ...list];
  }
  const next = [...list];
  next[index] = item;
  return next;
}

function getErrorMessage(err: unknown): string {
  if (typeof err === "string") return err;
  if (err && typeof err === "object") {
    if ("message" in err && typeof (err as { message: unknown }).message === "string") {
      return (err as { message: string }).message;
    }
    if ("error" in err) {
      const nested = (err as { error?: { message?: unknown } }).error;
      if (nested && typeof nested.message === "string") return nested.message;
    }
  }
  return "An unexpected error occurred.";
}

const BROWSER_FALLBACK_STATE: AppStateSnapshot = {
  lifecycleState: "disconnected",
  hotspot: {
    state: "off",
    isAvailable: true,
    isEnabled: false,
    canStartProgrammatically: true,
    ssid: null,
    passphrase: null,
    maxClientCount: 8,
    clientCount: 0,
    tetheringOperationalState: "Off",
    capabilityStatus: "Preview",
    message: "Run inside the Tauri desktop window to inspect Windows Mobile Hotspot.",
    manualInstructions: [
      "Open Windows Settings > Network & internet > Mobile hotspot.",
      "Turn on Mobile hotspot and share over Wi-Fi.",
      "Connect your Android phone to the Windows hotspot Wi-Fi.",
    ],
  },
  network: {
    interfaces: [],
    selectedHost: null,
    portBindable: true,
    firewallStatus: "unknown",
    firewallMessage: "Firewall status is checked by the native desktop backend.",
    reachabilityHints: [],
  },
  server: {
    running: false,
    host: null,
    port: 8443,
    fingerprint: null,
    startedAt: null,
    error: null,
  },
  session: null,
  connectedDevice: null,
  trustedDevices: [],
  transfers: [],
  settings: {
    destinationDir: "Downloads\\DropLink",
    maxFileSizeBytes: 10 * 1024 * 1024 * 1024,
    port: 8443,
    deviceName: "Windows PC",
    theme: "light",
  },
};

export function useDropLink() {
  const [state, setState] = useState<AppStateSnapshot | null>(null);
  const [loading, setLoading] = useState<boolean>(true);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [isDraggingFiles, setIsDraggingFiles] = useState<boolean>(false);
  const mountedRef = useRef(true);

  const refreshState = useCallback(async () => {
    try {
      const snapshot = await tauriApi.getAppState();
      if (mountedRef.current) {
        setState(snapshot);
        setErrorBanner(null);
      }
    } catch (err) {
      if (!isTauriRuntime()) {
        if (mountedRef.current) {
          setState(BROWSER_FALLBACK_STATE);
        }
      } else if (mountedRef.current) {
        setErrorBanner(getErrorMessage(err));
      }
    } finally {
      if (mountedRef.current) {
        setLoading(false);
      }
    }
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    void refreshState();

    const unlisteners: Array<() => void> = [];
    let cancelled = false;

    async function subscribe() {
      try {
        const u1 = await tauriApi.onStateChanged(({ lifecycleState }) => {
          setState((prev) => (prev ? { ...prev, lifecycleState } : prev));
        });
        const u2 = await tauriApi.onHotspotUpdated((hotspot) => {
          setState((prev) => (prev ? { ...prev, hotspot } : prev));
        });
        const u3 = await tauriApi.onSessionUpdated((session) => {
          setState((prev) => (prev ? { ...prev, session } : prev));
        });
        const u4 = await tauriApi.onDeviceConnected((device) => {
          setState((prev) => {
            if (!prev) return prev;
            const others = prev.trustedDevices.filter((d) => d.deviceId !== device.deviceId);
            return {
              ...prev,
              connectedDevice: device,
              trustedDevices: [device, ...others],
            };
          });
        });
        const u5 = await tauriApi.onDeviceDisconnected(({ deviceId }) => {
          setState((prev) => {
            if (!prev) return prev;
            const trustedDevices = prev.trustedDevices.map((d) =>
              d.deviceId === deviceId ? { ...d, isConnected: false } : d,
            );
            const connectedDevice =
              prev.connectedDevice?.deviceId === deviceId ? null : prev.connectedDevice;
            return { ...prev, connectedDevice, trustedDevices };
          });
        });
        const u6 = await tauriApi.onTransferUpdated((transfer) => {
          setState((prev) =>
            prev ? { ...prev, transfers: upsertTransfer(prev.transfers, transfer) } : prev,
          );
        });
        const u7 = await tauriApi.onServerError(({ message }) => {
          setErrorBanner(message);
        });
        const u8 = await tauriApi.onClipboardUpdated((clipboard) => {
          setState((prev) => (prev ? { ...prev, clipboard } : prev));
        });
        const u9 = await tauriApi.onLinkShared((link) => {
          setState((prev) =>
            prev
              ? {
                  ...prev,
                  sharedLinks: [link, ...(prev.sharedLinks ?? [])].slice(0, 100),
                }
              : prev,
          );
        });
        const u10 = await tauriApi.onFileDragDrop({
          onEnter: () => setIsDraggingFiles(true),
          onLeave: () => setIsDraggingFiles(false),
          onDrop: (paths) => {
            void (async () => {
              try {
                const queued = await tauriApi.queueFiles(paths);
                setState((prev) => {
                  if (!prev) return prev;
                  let nextTransfers = prev.transfers;
                  for (const item of queued) {
                    nextTransfers = upsertTransfer(nextTransfers, item);
                  }
                  return { ...prev, transfers: nextTransfers };
                });
              } catch (err) {
                setErrorBanner(getErrorMessage(err));
              }
            })();
          },
        });

        const u11 = await tauriApi.onSyncRulesUpdated((syncRules) => {
          setState((prev) => (prev ? { ...prev, syncRules } : prev));
        });

        const all = [u1, u2, u3, u4, u5, u6, u7, u8, u9, u10, u11];
        if (cancelled) {
          all.forEach((u) => u());
        } else {
          unlisteners.push(...all);
        }
      } catch {
        // Not running inside a Tauri webview (e.g. unit test without drag-drop mock or plain browser)
      }
    }

    void subscribe();

    return () => {
      mountedRef.current = false;
      cancelled = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [refreshState]);

  const runAction = useCallback(
    async <T>(actionName: string, fn: () => Promise<T>): Promise<T | null> => {
      setBusyAction(actionName);
      setErrorBanner(null);
      try {
        return await fn();
      } catch (err) {
        setErrorBanner(getErrorMessage(err));
        return null;
      } finally {
        if (mountedRef.current) {
          setBusyAction(null);
        }
      }
    },
    [],
  );

  const startHotspot = useCallback(async () => {
    const hotspot = await runAction("startHotspot", () => tauriApi.startHotspot());
    if (hotspot) {
      setState((prev) => (prev ? { ...prev, hotspot } : prev));
      await refreshState();
    }
  }, [runAction, refreshState]);

  const openHotspotSettings = useCallback(async () => {
    await runAction("openHotspotSettings", () => tauriApi.openHotspotSettings());
  }, [runAction]);

  const refreshDiagnostics = useCallback(async () => {
    const [hotspot, network] = await Promise.all([
      tauriApi.getHotspotStatus().catch(() => null),
      tauriApi.getNetworkDiagnostics().catch(() => null),
    ]);
    setState((prev) => {
      if (!prev) return prev;
      return {
        ...prev,
        hotspot: hotspot ?? prev.hotspot,
        network: network ?? prev.network,
      };
    });
  }, []);

  const allowFirewallPort = useCallback(async () => {
    const network = await runAction("allowFirewall", () => tauriApi.allowFirewallPort());
    if (network) {
      setState((prev) => (prev ? { ...prev, network } : prev));
    }
  }, [runAction]);

  const startServer = useCallback(async () => {
    const server = await runAction("startServer", () => tauriApi.startServer());
    if (server) {
      await refreshState();
    }
  }, [runAction, refreshState]);

  const stopServer = useCallback(async () => {
    const server = await runAction("stopServer", () => tauriApi.stopServer());
    if (server) {
      await refreshState();
    }
  }, [runAction, refreshState]);

  const regenerateSession = useCallback(async () => {
    const session = await runAction("regenerateSession", () =>
      tauriApi.regeneratePairingSession(),
    );
    if (session) {
      setState((prev) =>
        prev
          ? {
              ...prev,
              session,
              lifecycleState: prev.connectedDevice ? prev.lifecycleState : "waiting_for_pairing",
            }
          : prev,
      );
    }
  }, [runAction]);

  const disconnectDevice = useCallback(async () => {
    await runAction("disconnectDevice", () => tauriApi.disconnectCurrentDevice());
    await refreshState();
  }, [runAction, refreshState]);

  const revokeDevice = useCallback(
    async (deviceId: string) => {
      await runAction(`revoke:${deviceId}`, () => tauriApi.revokeDevice(deviceId));
      const trustedDevices = await tauriApi.getTrustedDevices().catch(() => null);
      setState((prev) => {
        if (!prev) return prev;
        return {
          ...prev,
          trustedDevices:
            trustedDevices ?? prev.trustedDevices.filter((d) => d.deviceId !== deviceId),
          connectedDevice:
            prev.connectedDevice?.deviceId === deviceId ? null : prev.connectedDevice,
        };
      });
    },
    [runAction],
  );

  const selectAndQueueFiles = useCallback(async () => {
    const paths = await runAction("pickFiles", () => tauriApi.pickFiles());
    if (paths && paths.length > 0) {
      const queued = await runAction("queueFiles", () => tauriApi.queueFiles(paths));
      if (queued) {
        setState((prev) => {
          if (!prev) return prev;
          let nextTransfers = prev.transfers;
          for (const item of queued) {
            nextTransfers = upsertTransfer(nextTransfers, item);
          }
          return { ...prev, transfers: nextTransfers };
        });
      }
    }
  }, [runAction]);

  const selectAndQueueFolder = useCallback(async () => {
    const paths = await runAction("pickFolder", () => tauriApi.pickFolder());
    if (paths && paths.length > 0) {
      const queued = await runAction("queueFiles", () => tauriApi.queueFiles(paths));
      if (queued) {
        setState((prev) => {
          if (!prev) return prev;
          let nextTransfers = prev.transfers;
          for (const item of queued) {
            nextTransfers = upsertTransfer(nextTransfers, item);
          }
          return { ...prev, transfers: nextTransfers };
        });
      }
    }
  }, [runAction]);

  const queueFilePaths = useCallback(
    async (paths: string[]) => {
      if (paths.length === 0) return;
      const queued = await runAction("queueFiles", () => tauriApi.queueFiles(paths));
      if (queued) {
        setState((prev) => {
          if (!prev) return prev;
          let nextTransfers = prev.transfers;
          for (const item of queued) {
            nextTransfers = upsertTransfer(nextTransfers, item);
          }
          return { ...prev, transfers: nextTransfers };
        });
      }
    },
    [runAction],
  );

  const cancelTransfer = useCallback(
    async (transferId: string) => {
      const updated = await runAction(`cancel:${transferId}`, () =>
        tauriApi.cancelTransfer(transferId),
      );
      if (updated) {
        setState((prev) =>
          prev ? { ...prev, transfers: upsertTransfer(prev.transfers, updated) } : prev,
        );
      }
    },
    [runAction],
  );

  const retryTransfer = useCallback(
    async (transferId: string) => {
      const updated = await runAction(`retry:${transferId}`, () =>
        tauriApi.retryTransfer(transferId),
      );
      if (updated) {
        setState((prev) =>
          prev ? { ...prev, transfers: upsertTransfer(prev.transfers, updated) } : prev,
        );
      }
    },
    [runAction],
  );

  const pauseTransfer = useCallback(
    async (transferId: string) => {
      const updated = await runAction(`pause:${transferId}`, () =>
        tauriApi.pauseTransfer(transferId),
      );
      if (updated) {
        setState((prev) =>
          prev ? { ...prev, transfers: upsertTransfer(prev.transfers, updated) } : prev,
        );
      }
    },
    [runAction],
  );

  const resumeTransfer = useCallback(
    async (transferId: string) => {
      const updated = await runAction(`resume:${transferId}`, () =>
        tauriApi.resumeTransfer(transferId),
      );
      if (updated) {
        setState((prev) =>
          prev ? { ...prev, transfers: upsertTransfer(prev.transfers, updated) } : prev,
        );
      }
    },
    [runAction],
  );

  const prioritizeTransfer = useCallback(
    async (transferId: string) => {
      const updated = await runAction(`prioritize:${transferId}`, () =>
        tauriApi.prioritizeTransfer(transferId),
      );
      if (updated) {
        setState((prev) =>
          prev
            ? {
                ...prev,
                transfers: [
                  updated,
                  ...prev.transfers.filter((t) => t.transferId !== transferId),
                ],
              }
            : prev,
        );
      }
    },
    [runAction],
  );

  const removeTransfer = useCallback(
    async (transferId: string) => {
      await runAction(`remove:${transferId}`, () => tauriApi.removeTransfer(transferId));
      setState((prev) =>
        prev
          ? {
              ...prev,
              transfers: prev.transfers.filter((t) => t.transferId !== transferId),
            }
          : prev,
      );
    },
    [runAction],
  );

  const clearCompleted = useCallback(async () => {
    await runAction("clearCompleted", () => tauriApi.clearCompletedTransfers());
    setState((prev) =>
      prev
        ? {
            ...prev,
            transfers: prev.transfers.filter(
              (t) =>
                t.status === "pending" ||
                t.status === "transferring" ||
                t.status === "paused",
            ),
          }
        : prev,
    );
  }, [runAction]);

  const openFileLocation = useCallback(
    async (path: string) => {
      await runAction("openFileLocation", () => tauriApi.openFileLocation(path));
    },
    [runAction],
  );

  const saveSettings = useCallback(
    async (settings: AppSettings) => {
      const saved = await runAction("saveSettings", () => tauriApi.updateSettings(settings));
      if (saved) {
        await refreshState();
        return true;
      }
      return false;
    },
    [runAction, refreshState],
  );

  const syncClipboard = useCallback(
    async (text?: string, preferImage?: boolean) => {
      const entry = await runAction("syncClipboard", () =>
        tauriApi.syncClipboardToDevices(text, preferImage),
      );
      if (entry) {
        setState((prev) => (prev ? { ...prev, clipboard: entry } : prev));
      }
      return entry;
    },
    [runAction],
  );

  const applyReceivedClipboard = useCallback(async () => {
    await runAction("applyClipboard", () => tauriApi.applyReceivedClipboard());
  }, [runAction]);

  const shareLink = useCallback(
    async (url: string, title?: string) => {
      const entry = await runAction("shareLink", () =>
        tauriApi.shareLinkToDevices(url, title),
      );
      if (entry) {
        setState((prev) =>
          prev
            ? {
                ...prev,
                sharedLinks: [entry, ...(prev.sharedLinks ?? [])].slice(0, 100),
              }
            : prev,
        );
      }
      return entry;
    },
    [runAction],
  );

  const regenerateWebReceiverPin = useCallback(async () => {
    const webReceiver = await runAction("regenWebPin", () =>
      tauriApi.regenerateWebReceiverPin(),
    );
    if (webReceiver) {
      setState((prev) => (prev ? { ...prev, webReceiver } : prev));
    }
    return webReceiver;
  }, [runAction]);

  const exportDiagnosticsReport = useCallback(async () => {
    return runAction("exportDiagnostics", () => tauriApi.exportDiagnosticsReport());
  }, [runAction]);

  const addSyncRule = useCallback(
    async (localDir: string, remoteLabel: string) => {
      const rules = await runAction("addSyncRule", () =>
        tauriApi.addSyncRule(localDir, remoteLabel),
      );
      if (rules) {
        setState((prev) => (prev ? { ...prev, syncRules: rules } : prev));
      }
      return rules;
    },
    [runAction],
  );

  const toggleSyncRule = useCallback(
    async (ruleId: string, paused: boolean) => {
      const rules = await runAction(`toggleSync:${ruleId}`, () =>
        tauriApi.toggleSyncRule(ruleId, paused),
      );
      if (rules) {
        setState((prev) => (prev ? { ...prev, syncRules: rules } : prev));
      }
      return rules;
    },
    [runAction],
  );

  const removeSyncRule = useCallback(
    async (ruleId: string) => {
      const rules = await runAction(`removeSync:${ruleId}`, () =>
        tauriApi.removeSyncRule(ruleId),
      );
      if (rules) {
        setState((prev) => (prev ? { ...prev, syncRules: rules } : prev));
      }
      return rules;
    },
    [runAction],
  );

  const triggerSyncRule = useCallback(
    async (ruleId: string) => {
      return runAction(`triggerSync:${ruleId}`, () => tauriApi.triggerSyncRule(ruleId));
    },
    [runAction],
  );

  const openDropZone = useCallback(async () => {
    await runAction("openDropZone", () => tauriApi.openDropZone());
  }, [runAction]);

  return {
    state,
    loading,
    busyAction,
    errorBanner,
    dismissError: () => setErrorBanner(null),
    isDraggingFiles,
    refreshState,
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
    queueFilePaths,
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
  };
}
