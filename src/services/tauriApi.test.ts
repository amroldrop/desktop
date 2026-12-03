import { beforeEach, describe, expect, it, vi } from "vitest";
import { TAURI_EVENTS, tauriApi } from "./tauriApi";

const { invokeMock, listenMock, openDialogMock, onDragDropMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn(),
  openDialogMock: vi.fn(),
  onDragDropMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: listenMock,
}));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: onDragDropMock,
  }),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: openDialogMock,
}));

describe("tauriApi", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("invokes core backend commands with exact names and camelCase payloads", async () => {
    invokeMock.mockResolvedValue({});

    await tauriApi.getAppState();
    expect(invokeMock).toHaveBeenCalledWith("get_app_state");

    await tauriApi.startHotspot();
    expect(invokeMock).toHaveBeenCalledWith("start_hotspot");

    await tauriApi.openHotspotSettings();
    expect(invokeMock).toHaveBeenCalledWith("open_hotspot_settings");

    await tauriApi.startServer();
    expect(invokeMock).toHaveBeenCalledWith("start_server");

    await tauriApi.stopServer();
    expect(invokeMock).toHaveBeenCalledWith("stop_server");

    await tauriApi.regeneratePairingSession();
    expect(invokeMock).toHaveBeenCalledWith("regenerate_pairing_session");

    await tauriApi.revokeDevice("dev-1");
    expect(invokeMock).toHaveBeenCalledWith("revoke_device", { deviceId: "dev-1" });

    await tauriApi.queueFiles(["C:\\file.txt"]);
    expect(invokeMock).toHaveBeenCalledWith("queue_files", { paths: ["C:\\file.txt"] });

    await tauriApi.cancelTransfer("tr-1");
    expect(invokeMock).toHaveBeenCalledWith("cancel_transfer", { transferId: "tr-1" });

    await tauriApi.retryTransfer("tr-2");
    expect(invokeMock).toHaveBeenCalledWith("retry_transfer", { transferId: "tr-2" });

    await tauriApi.updateSettings({
      destinationDir: "C:\\DropLink",
      maxFileSizeBytes: 1048576,
      port: 8443,
      deviceName: "Surface",
      theme: "dark",
    });
    expect(invokeMock).toHaveBeenCalledWith("update_settings", {
      settings: {
        destinationDir: "C:\\DropLink",
        maxFileSizeBytes: 1048576,
        port: 8443,
        deviceName: "Surface",
        theme: "dark",
      },
    });
  });

  it("normalizes single or multiple dialog selections", async () => {
    openDialogMock.mockResolvedValueOnce(["C:\\a.jpg", "C:\\b.jpg"]);
    expect(await tauriApi.pickFiles()).toEqual(["C:\\a.jpg", "C:\\b.jpg"]);

    openDialogMock.mockResolvedValueOnce(null);
    expect(await tauriApi.pickFiles()).toEqual([]);

    openDialogMock.mockResolvedValueOnce("D:\\Incoming");
    expect(await tauriApi.pickDestinationFolder()).toBe("D:\\Incoming");
  });

  it("subscribes to Tauri events and drag-drop events", async () => {
    const unlisten = vi.fn();
    listenMock.mockResolvedValue(unlisten);
    onDragDropMock.mockResolvedValue(unlisten);

    const stateHandler = vi.fn();
    await tauriApi.onStateChanged(stateHandler);
    expect(listenMock).toHaveBeenCalledWith(TAURI_EVENTS.STATE_CHANGED, expect.any(Function));

    const cb = listenMock.mock.calls[0][1];
    cb({ payload: { lifecycleState: "connected" } });
    expect(stateHandler).toHaveBeenCalledWith({ lifecycleState: "connected" });

    const onEnter = vi.fn();
    const onLeave = vi.fn();
    const onDrop = vi.fn();
    await tauriApi.onFileDragDrop({ onEnter, onLeave, onDrop });
    const dragCb = onDragDropMock.mock.calls[0][0];
    dragCb({ payload: { type: "enter" } });
    expect(onEnter).toHaveBeenCalledTimes(1);
    dragCb({ payload: { type: "drop", paths: ["C:\\photo.png"] } });
    expect(onLeave).toHaveBeenCalledTimes(1);
    expect(onDrop).toHaveBeenCalledWith(["C:\\photo.png"]);
  });
});
