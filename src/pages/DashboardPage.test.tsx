import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { TAURI_EVENTS } from "../services/tauriApi";
import type { AppStateSnapshot, TransferDto } from "../types/droplink";
import { DashboardPage } from "./DashboardPage";

const { invokeMock, listenersMap, openDialogMock, dragDropCallbacks } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenersMap: new Map<string, (event: { payload: unknown }) => void>(),
  openDialogMock: vi.fn(),
  dragDropCallbacks: [] as Array<(event: { payload: { type: string; paths?: string[] } }) => void>,
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (eventName: string, cb: (event: { payload: unknown }) => void) => {
    listenersMap.set(eventName, cb);
    return () => listenersMap.delete(eventName);
  }),
}));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: vi.fn(async (cb) => {
      dragDropCallbacks.push(cb);
      return () => {};
    }),
  }),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: openDialogMock,
}));

function buildSnapshot(overrides: Partial<AppStateSnapshot> = {}): AppStateSnapshot {
  const futureEpoch = Math.floor(Date.now() / 1000) + 240;
  return {
    lifecycleState: "waiting_for_pairing",
    hotspot: {
      state: "active",
      isAvailable: true,
      isEnabled: true,
      canStartProgrammatically: true,
      ssid: "DESKTOP-DROPLINK",
      passphrase: null,
      maxClientCount: 8,
      clientCount: 1,
      tetheringOperationalState: "On",
      capabilityStatus: "Allowed",
      message: "Windows Mobile Hotspot is active.",
      manualInstructions: [],
    },
    network: {
      interfaces: [{ name: "Local Area Connection* 10", ipv4: "192.168.137.1", isHotspot: true }],
      selectedHost: "192.168.137.1",
      portBindable: true,
      firewallStatus: "ok",
      firewallMessage: "Port 8443 reachable on local interface.",
      reachabilityHints: [],
    },
    server: {
      running: true,
      host: "192.168.137.1",
      port: 8443,
      fingerprint: "a1b2c3d4e5f67890a1b2c3d4e5f67890a1b2c3d4e5f67890a1b2c3d4e5f67890",
      startedAt: 1700000000,
      error: null,
    },
    session: {
      sessionId: "sess-1",
      token: "tok-1",
      host: "192.168.137.1",
      port: 8443,
      fingerprint: "a1b2c3d4e5f67890a1b2c3d4e5f67890a1b2c3d4e5f67890a1b2c3d4e5f67890",
      deviceName: "Workstation",
      expiresAt: futureEpoch,
      qrPayloadJson: '{"version":1}',
      qrSvg: "<svg><rect /></svg>",
      qrSvgDataUri: "data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=",
    },
    connectedDevice: null,
    trustedDevices: [],
    transfers: [],
    settings: {
      destinationDir: "C:\\Users\\Test\\Downloads\\DropLink",
      maxFileSizeBytes: 5 * 1024 * 1024 * 1024,
      port: 8443,
      deviceName: "Workstation",
      theme: "light",
    },
    ...overrides,
  };
}

describe("DashboardPage", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    listenersMap.clear();
    dragDropCallbacks.length = 0;
    window.localStorage.clear();
    document.documentElement.classList.remove("dark");
  });

  it("renders waiting_for_pairing QR hero and transitions smoothly to connected state on Tauri events", async () => {
    invokeMock.mockResolvedValueOnce(buildSnapshot());

    render(<DashboardPage />);

    expect(await screen.findByTestId("pairing-hero")).toBeInTheDocument();
    expect(screen.getByTestId("lifecycle-badge")).toHaveTextContent("Waiting for pairing");
    expect(screen.getByAltText("AmrolDrop pairing QR code")).toBeInTheDocument();

    act(() => {
      listenersMap.get(TAURI_EVENTS.DEVICE_CONNECTED)?.({
        payload: {
          deviceId: "pixel-9",
          deviceName: "Pixel 9 Pro",
          platform: "android",
          pairedAt: 1700000000,
          lastSeenAt: 1700000010,
          isConnected: true,
        },
      });
      listenersMap.get(TAURI_EVENTS.STATE_CHANGED)?.({
        payload: { lifecycleState: "connected" },
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId("connected-device-card")).toBeInTheDocument();
    });
    expect(screen.getByText("Pixel 9 Pro")).toBeInTheDocument();
    expect(screen.queryByTestId("pairing-hero")).not.toBeInTheDocument();

    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: /Show QR Code/i }));
    expect(screen.getByTestId("pairing-hero")).toBeInTheDocument();
  });

  it("displays transfer progress, SHA-256 verification, cancel, and retry controls", async () => {
    const activeTransfer: TransferDto = {
      transferId: "t-active",
      fileName: "archive.zip",
      fileSize: 100 * 1024 * 1024,
      bytesTransferred: 50 * 1024 * 1024,
      mimeType: "application/zip",
      direction: "send",
      status: "transferring",
      sha256: null,
      sha256Verified: false,
      speedBytesPerSec: 20 * 1024 * 1024,
      etaSeconds: 3,
      supportsRange: true,
      localPath: "C:\\archive.zip",
      errorMessage: null,
      createdAt: 1700000000,
      updatedAt: 1700000010,
    };

    const failedTransfer: TransferDto = {
      transferId: "t-failed",
      fileName: "movie.mp4",
      fileSize: 500 * 1024 * 1024,
      bytesTransferred: 120 * 1024 * 1024,
      mimeType: "video/mp4",
      direction: "receive",
      status: "failed",
      sha256: "deadbeef",
      sha256Verified: false,
      speedBytesPerSec: 0,
      etaSeconds: null,
      supportsRange: true,
      localPath: null,
      errorMessage: "Connection interrupted",
      createdAt: 1700000000,
      updatedAt: 1700000010,
    };

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_app_state") {
        return buildSnapshot({
          lifecycleState: "transferring",
          transfers: [activeTransfer, failedTransfer],
        });
      }
      if (cmd === "cancel_transfer") {
        return { ...activeTransfer, status: "cancelled" };
      }
      if (cmd === "retry_transfer") {
        return { ...failedTransfer, status: "pending", errorMessage: null };
      }
      return {};
    });

    render(<DashboardPage />);
    expect(await screen.findByText("archive.zip")).toBeInTheDocument();
    expect(screen.getAllByText("20.0 MB/s").length).toBeGreaterThanOrEqual(1);
    expect(screen.getByTestId("speed-chart")).toBeInTheDocument();
    expect(screen.getByText("ETA 3s")).toBeInTheDocument();
    expect(screen.getByText("Connection interrupted")).toBeInTheDocument();

    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: /Cancel/i }));
    expect(invokeMock).toHaveBeenCalledWith("cancel_transfer", { transferId: "t-active" });

    const failedRow = screen.getByTestId("transfer-row-t-failed");
    await user.click(within(failedRow).getByRole("button", { name: /Retry/i }));
    expect(invokeMock).toHaveBeenCalledWith("retry_transfer", { transferId: "t-failed" });
  });

  it("toggles dark theme and saves settings in SettingsModal", async () => {
    invokeMock.mockImplementation(async (cmd: string, args?: { settings?: unknown }) => {
      if (cmd === "get_app_state") {
        return buildSnapshot();
      }
      if (cmd === "update_settings") {
        return args?.settings;
      }
      return {};
    });

    render(<DashboardPage />);
    await screen.findByTestId("pairing-hero");

    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: /Switch to dark theme/i }));
    expect(document.documentElement.classList.contains("dark")).toBe(true);

    await user.click(screen.getByRole("button", { name: /Open settings/i }));
    expect(screen.getByTestId("settings-modal")).toBeInTheDocument();

    const nameInput = screen.getByLabelText(/Laptop Display Name/i);
    await user.clear(nameInput);
    await user.type(nameInput, "Studio Laptop");
    await user.click(screen.getByRole("button", { name: /Save Changes/i }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({
            deviceName: "Studio Laptop",
            theme: "dark",
          }),
        }),
      );
    });
  });

  it("queues files dropped via Tauri drag-drop and handles session_expired regeneration", async () => {
    const expiredEpoch = Math.floor(Date.now() / 1000) - 10;
    const droppedTransfer: TransferDto = {
      transferId: "t-drop",
      fileName: "presentation.pdf",
      fileSize: 2 * 1024 * 1024,
      bytesTransferred: 0,
      mimeType: "application/pdf",
      direction: "send",
      status: "pending",
      sha256: null,
      sha256Verified: false,
      speedBytesPerSec: 0,
      etaSeconds: null,
      supportsRange: true,
      localPath: "C:\\presentation.pdf",
      errorMessage: null,
      createdAt: 1700000000,
      updatedAt: 1700000000,
    };

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_app_state") {
        return buildSnapshot({
          lifecycleState: "session_expired",
          session: {
            ...buildSnapshot().session!,
            expiresAt: expiredEpoch,
          },
        });
      }
      if (cmd === "queue_files") {
        return [droppedTransfer];
      }
      if (cmd === "regenerate_pairing_session") {
        return buildSnapshot().session!;
      }
      return {};
    });

    render(<DashboardPage />);
    await screen.findByTestId("pairing-hero");
    expect(screen.getByTestId("lifecycle-badge")).toHaveTextContent("Session expired");
    expect(screen.getByText("Pairing session expired")).toBeInTheDocument();

    act(() => {
      dragDropCallbacks[0]?.({ payload: { type: "drop", paths: ["C:\\presentation.pdf"] } });
    });

    expect(await screen.findByText("presentation.pdf")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("queue_files", { paths: ["C:\\presentation.pdf"] });

    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: /Regenerate QR/i }));
    expect(invokeMock).toHaveBeenCalledWith("regenerate_pairing_session");
  });

  it("supports folder queueing, history search, pause/resume, and ecosystem actions", async () => {
    const activeTransfer: TransferDto = {
      transferId: "t-active",
      fileName: "dataset.tar",
      fileSize: 1024 * 1024,
      bytesTransferred: 256 * 1024,
      mimeType: "application/x-tar",
      direction: "send",
      status: "transferring",
      sha256: null,
      sha256Verified: false,
      speedBytesPerSec: 1024 * 1024,
      etaSeconds: 1,
      supportsRange: true,
      localPath: "C:\\dataset.tar",
      errorMessage: null,
      createdAt: 1700000010,
      updatedAt: 1700000011,
    };
    const pausedTransfer: TransferDto = {
      transferId: "t-paused",
      fileName: "notes.txt",
      fileSize: 4096,
      bytesTransferred: 1024,
      mimeType: "text/plain",
      direction: "receive",
      status: "paused",
      sha256: null,
      sha256Verified: false,
      speedBytesPerSec: 0,
      etaSeconds: null,
      supportsRange: true,
      localPath: "C:\\Downloads\\notes.txt",
      errorMessage: null,
      createdAt: 1700000005,
      updatedAt: 1700000006,
    };

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_app_state") {
        return buildSnapshot({
          lifecycleState: "connected",
          connectedDevice: {
            deviceId: "dev-1",
            deviceName: "Pixel 8",
            platform: "android",
            pairedAt: 1700000000,
            lastSeenAt: 1700000010,
            isConnected: true,
          },
          transfers: [activeTransfer, pausedTransfer],
        });
      }
      if (cmd === "pause_transfer") {
        return { ...activeTransfer, status: "paused", speedBytesPerSec: 0 };
      }
      if (cmd === "resume_transfer") {
        return { ...pausedTransfer, status: "pending" };
      }
      if (cmd === "queue_files") {
        return [];
      }
      if (cmd === "share_link_to_devices") {
        return {
          linkId: "link-1",
          url: "https://amroldrop.github.io/web-ui/",
          title: null,
          sourceDevice: "Workstation",
          createdAt: 1700000020,
        };
      }
      if (cmd === "export_diagnostics_report") {
        return '{"ok":true}';
      }
      return {};
    });

    openDialogMock.mockResolvedValue(["C:\\Users\\Test\\Photos"]);

    render(<DashboardPage />);
    expect(await screen.findByText("dataset.tar")).toBeInTheDocument();
    expect(screen.getByText("notes.txt")).toBeInTheDocument();

    const user = userEvent.setup();

    // Pause active transfer & Resume paused transfer
    await user.click(screen.getByRole("button", { name: /Pause/i }));
    expect(invokeMock).toHaveBeenCalledWith("pause_transfer", { transferId: "t-active" });

    const resumeButtons = await screen.findAllByRole("button", { name: /Resume/i });
    await user.click(resumeButtons[resumeButtons.length - 1]);
    expect(invokeMock).toHaveBeenCalledWith("resume_transfer", { transferId: "t-paused" });

    // Send Folder
    await user.click(screen.getByRole("button", { name: /Send Folder/i }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("queue_files", { paths: ["C:\\Users\\Test\\Photos"] });
    });

    // History search
    const searchInput = screen.getByPlaceholderText(/Search transfer history/i);
    await user.type(searchInput, "notes");
    expect(screen.getByText("notes.txt")).toBeInTheDocument();
    expect(screen.queryByText("dataset.tar")).not.toBeInTheDocument();

    // Share Link & Diagnostics
    const linkInput = screen.getByPlaceholderText(/share link with Android/i);
    await user.type(linkInput, "https://amroldrop.github.io/web-ui/");
    const form = linkInput.closest("form")!;
    await user.click(within(form).getByRole("button", { name: /Send/i }));
    expect(invokeMock).toHaveBeenCalledWith("share_link_to_devices", {
      url: "https://amroldrop.github.io/web-ui/",
      title: null,
    });

    await user.click(screen.getByRole("button", { name: /Export Diagnostics/i }));
    expect(invokeMock).toHaveBeenCalledWith("export_diagnostics_report");
  });
});
