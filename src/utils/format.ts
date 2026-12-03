import type { LifecycleState, TransferDto } from "../types/droplink";

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const exponent = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / Math.pow(1024, exponent);
  const decimals = exponent === 0 ? 0 : value >= 100 ? 0 : value >= 10 ? 1 : 2;
  return `${value.toFixed(decimals)} ${units[exponent]}`;
}

export function formatSpeed(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return "0.0 MB/s";
  const mbPerSec = bytesPerSec / (1024 * 1024);
  if (mbPerSec >= 0.1) {
    return `${mbPerSec.toFixed(mbPerSec >= 100 ? 0 : 1)} MB/s`;
  }
  const kbPerSec = bytesPerSec / 1024;
  return `${kbPerSec.toFixed(0)} KB/s`;
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) {
    return "—";
  }
  const rounded = Math.ceil(seconds);
  if (rounded < 60) return `${rounded}s`;
  const mins = Math.floor(rounded / 60);
  const secs = rounded % 60;
  if (mins < 60) return `${mins}m ${secs.toString().padStart(2, "0")}s`;
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  return `${hours}h ${remMins.toString().padStart(2, "0")}m`;
}

export function formatCountdown(expiresAtEpochSeconds: number, nowMs: number = Date.now()): {
  label: string;
  expired: boolean;
  secondsRemaining: number;
} {
  const remaining = Math.max(0, Math.floor(expiresAtEpochSeconds - nowMs / 1000));
  if (remaining <= 0) {
    return { label: "Expired", expired: true, secondsRemaining: 0 };
  }
  const mins = Math.floor(remaining / 60);
  const secs = remaining % 60;
  return {
    label: `${mins.toString().padStart(2, "0")}:${secs.toString().padStart(2, "0")}`,
    expired: false,
    secondsRemaining: remaining,
  };
}

export function formatRelativeTime(epochSecondsOrMs: number, nowMs: number = Date.now()): string {
  const tsMs = epochSecondsOrMs < 1e12 ? epochSecondsOrMs * 1000 : epochSecondsOrMs;
  const diffSec = Math.max(0, Math.floor((nowMs - tsMs) / 1000));
  if (diffSec < 15) return "Just now";
  if (diffSec < 60) return `${diffSec}s ago`;
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  return `${days}d ago`;
}

export function formatFingerprintShort(fingerprint: string | null | undefined): string {
  if (!fingerprint) return "Unavailable";
  const clean = fingerprint.trim().toLowerCase();
  if (clean.length <= 16) return clean;
  return `${clean.slice(0, 8)}…${clean.slice(-8)}`;
}

export function calculateProgressPercent(bytesTransferred: number, fileSize: number): number {
  if (!Number.isFinite(fileSize) || fileSize <= 0) return 0;
  const pct = (bytesTransferred / fileSize) * 100;
  return Math.max(0, Math.min(100, Math.round(pct * 10) / 10));
}

export function getSha256Label(transfer: TransferDto): {
  label: string;
  tone: "verified" | "pending" | "failed" | "none";
} {
  if (transfer.sha256Verified) {
    return { label: "SHA-256 verified", tone: "verified" };
  }
  if (transfer.status === "failed" && transfer.sha256) {
    return { label: "Verification failed", tone: "failed" };
  }
  if (transfer.status === "completed") {
    return { label: transfer.sha256 ? "Checksum recorded" : "Completed", tone: "pending" };
  }
  if (transfer.status === "transferring" || transfer.status === "pending") {
    return { label: "Hashing stream…", tone: "pending" };
  }
  return { label: "Not verified", tone: "none" };
}

export type FileCategory =
  | "image"
  | "video"
  | "audio"
  | "document"
  | "archive"
  | "code"
  | "other";

export function getFileCategory(filename: string): FileCategory {
  const ext = filename.split(".").pop()?.toLowerCase() ?? "";
  if (["jpg", "jpeg", "png", "gif", "webp", "svg", "heic", "bmp", "avif"].includes(ext)) {
    return "image";
  }
  if (["mp4", "mov", "mkv", "avi", "webm", "m4v"].includes(ext)) {
    return "video";
  }
  if (["mp3", "wav", "flac", "aac", "ogg", "m4a"].includes(ext)) {
    return "audio";
  }
  if (["pdf", "doc", "docx", "txt", "md", "rtf", "xls", "xlsx", "ppt", "pptx", "csv"].includes(ext)) {
    return "document";
  }
  if (["zip", "rar", "7z", "tar", "gz", "bz2", "xz"].includes(ext)) {
    return "archive";
  }
  if (["ts", "tsx", "js", "jsx", "rs", "py", "dart", "json", "yaml", "yml", "toml", "html", "css"].includes(ext)) {
    return "code";
  }
  return "other";
}

export function validatePort(port: number): string | null {
  if (!Number.isInteger(port) || port < 1024 || port > 65535) {
    return "Port must be an integer between 1024 and 65535.";
  }
  return null;
}

export function validateMaxFileSizeMb(mb: number): string | null {
  if (!Number.isFinite(mb) || mb < 1 || mb > 102400) {
    return "Max file size must be between 1 MB and 102,400 MB (100 GB).";
  }
  return null;
}

export function validateDeviceName(name: string): string | null {
  const trimmed = name.trim();
  if (trimmed.length < 2 || trimmed.length > 48) {
    return "Display name must be 2 to 48 characters.";
  }
  return null;
}

export interface LifecycleMeta {
  label: string;
  tone: "neutral" | "info" | "success" | "warning" | "danger";
  pulse: boolean;
  description: string;
}

export const LIFECYCLE_META: Record<LifecycleState, LifecycleMeta> = {
  disconnected: {
    label: "Disconnected",
    tone: "neutral",
    pulse: false,
    description: "Hotspot and local server are idle.",
  },
  hotspot_starting: {
    label: "Hotspot starting",
    tone: "info",
    pulse: true,
    description: "Initializing Windows Mobile Hotspot…",
  },
  hotspot_ready: {
    label: "Hotspot ready",
    tone: "info",
    pulse: false,
    description: "Mobile Hotspot is active. Ready to start server.",
  },
  server_starting: {
    label: "Server starting",
    tone: "info",
    pulse: true,
    description: "Starting local encrypted HTTPS server…",
  },
  waiting_for_pairing: {
    label: "Waiting for pairing",
    tone: "info",
    pulse: true,
    description: "Scan the QR code with AmrolDrop on Android.",
  },
  pairing: {
    label: "Pairing",
    tone: "info",
    pulse: true,
    description: "Verifying device handshake & TLS fingerprint…",
  },
  connected: {
    label: "Connected",
    tone: "success",
    pulse: false,
    description: "Encrypted local link established.",
  },
  transferring: {
    label: "Transferring",
    tone: "success",
    pulse: true,
    description: "Streaming files over local Wi-Fi.",
  },
  connection_lost: {
    label: "Connection lost",
    tone: "danger",
    pulse: false,
    description: "Phone disconnected or network changed.",
  },
  reconnecting: {
    label: "Reconnecting",
    tone: "warning",
    pulse: true,
    description: "Attempting seamless session resume…",
  },
  session_expired: {
    label: "Session expired",
    tone: "warning",
    pulse: false,
    description: "Pairing QR expired. Regenerate to pair a device.",
  },
};
