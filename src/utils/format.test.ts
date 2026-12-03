import { describe, expect, it } from "vitest";
import type { LifecycleState, TransferDto } from "../types/droplink";
import {
  calculateProgressPercent,
  formatBytes,
  formatCountdown,
  formatEta,
  formatFingerprintShort,
  formatSpeed,
  getFileCategory,
  getSha256Label,
  LIFECYCLE_META,
  validateDeviceName,
  validateMaxFileSizeMb,
  validatePort,
} from "./format";

function makeTransfer(overrides: Partial<TransferDto> = {}): TransferDto {
  return {
    transferId: "t-1",
    fileName: "video.mp4",
    fileSize: 1000,
    bytesTransferred: 500,
    mimeType: "video/mp4",
    direction: "send",
    status: "transferring",
    sha256: null,
    sha256Verified: false,
    speedBytesPerSec: 1024 * 1024,
    etaSeconds: 10,
    supportsRange: true,
    localPath: null,
    errorMessage: null,
    createdAt: 1700000000,
    updatedAt: 1700000000,
    ...overrides,
  };
}

describe("format utilities", () => {
  it("formats byte sizes cleanly", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024)).toBe("1.00 KB");
    expect(formatBytes(15 * 1024 * 1024)).toBe("15.0 MB");
    expect(formatBytes(2.5 * 1024 * 1024 * 1024)).toBe("2.50 GB");
  });

  it("formats transfer speeds in MB/s or KB/s", () => {
    expect(formatSpeed(0)).toBe("0.0 MB/s");
    expect(formatSpeed(64 * 1024)).toBe("64 KB/s");
    expect(formatSpeed(12.5 * 1024 * 1024)).toBe("12.5 MB/s");
  });

  it("formats ETA durations", () => {
    expect(formatEta(null)).toBe("—");
    expect(formatEta(9)).toBe("9s");
    expect(formatEta(125)).toBe("2m 05s");
    expect(formatEta(3665)).toBe("1h 01m");
  });

  it("formats QR session countdown and expiry", () => {
    const now = 1_700_000_000_000;
    expect(formatCountdown(1_700_000_185, now)).toEqual({
      label: "03:05",
      expired: false,
      secondsRemaining: 185,
    });
    expect(formatCountdown(1_699_999_990, now)).toEqual({
      label: "Expired",
      expired: true,
      secondsRemaining: 0,
    });
  });

  it("computes progress percent and fingerprint shortening", () => {
    expect(calculateProgressPercent(500, 1000)).toBe(50);
    expect(calculateProgressPercent(1200, 1000)).toBe(100);
    expect(calculateProgressPercent(0, 0)).toBe(0);
    expect(formatFingerprintShort("abcdef1234567890abcdef1234567890")).toBe(
      "abcdef12…34567890",
    );
  });

  it("derives SHA-256 verification status labels", () => {
    expect(getSha256Label(makeTransfer({ sha256Verified: true, status: "completed" }))).toEqual({
      label: "SHA-256 verified",
      tone: "verified",
    });
    expect(
      getSha256Label(makeTransfer({ sha256: "abc", sha256Verified: false, status: "failed" })),
    ).toEqual({
      label: "Verification failed",
      tone: "failed",
    });
    expect(getSha256Label(makeTransfer({ status: "transferring" }))).toEqual({
      label: "Hashing stream…",
      tone: "pending",
    });
  });

  it("classifies file extensions into categories", () => {
    expect(getFileCategory("photo.HEIC")).toBe("image");
    expect(getFileCategory("clip.mkv")).toBe("video");
    expect(getFileCategory("track.flac")).toBe("audio");
    expect(getFileCategory("report.pdf")).toBe("document");
    expect(getFileCategory("bundle.7z")).toBe("archive");
    expect(getFileCategory("main.rs")).toBe("code");
    expect(getFileCategory("data.bin")).toBe("other");
  });

  it("validates settings fields", () => {
    expect(validatePort(8443)).toBeNull();
    expect(validatePort(80)).not.toBeNull();
    expect(validatePort(70000)).not.toBeNull();

    expect(validateMaxFileSizeMb(1024)).toBeNull();
    expect(validateMaxFileSizeMb(0)).not.toBeNull();

    expect(validateDeviceName("ThinkPad")).toBeNull();
    expect(validateDeviceName("A")).not.toBeNull();
  });

  it("defines metadata for all 11 lifecycle states", () => {
    const states: LifecycleState[] = [
      "disconnected",
      "hotspot_starting",
      "hotspot_ready",
      "server_starting",
      "waiting_for_pairing",
      "pairing",
      "connected",
      "transferring",
      "connection_lost",
      "reconnecting",
      "session_expired",
    ];
    for (const s of states) {
      expect(LIFECYCLE_META[s].label.length).toBeGreaterThan(0);
    }
  });
});
