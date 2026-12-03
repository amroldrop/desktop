import React, { useEffect, useState } from "react";
import { Check, Copy, QrCode, RefreshCw, Shield, Smartphone } from "lucide-react";
import type { LifecycleState, PairingSessionInfo, ServerStatus } from "../types/droplink";
import { formatCountdown, formatFingerprintShort } from "../utils/format";

interface PairingHeroProps {
  session: PairingSessionInfo | null;
  server: ServerStatus;
  lifecycleState: LifecycleState;
  busyAction: string | null;
  onStartServer: () => void;
  onRegenerateSession: () => void;
  onCloseQr?: () => void;
  isOverlayForConnected?: boolean;
}

export const PairingHero: React.FC<PairingHeroProps> = ({
  session,
  server,
  lifecycleState,
  busyAction,
  onStartServer,
  onRegenerateSession,
  onCloseQr,
  isOverlayForConnected = false,
}) => {
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [copiedPayload, setCopiedPayload] = useState(false);

  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  const countdown = session
    ? formatCountdown(session.expiresAt, nowMs)
    : { label: "—", expired: false, secondsRemaining: 0 };

  const isExpired =
    lifecycleState === "session_expired" || (session !== null && countdown.expired);

  const handleCopyPayload = async () => {
    if (!session?.qrPayloadJson) return;
    try {
      await navigator.clipboard.writeText(session.qrPayloadJson);
      setCopiedPayload(true);
      window.setTimeout(() => setCopiedPayload(false), 1800);
    } catch {
      // Clipboard unavailable in restricted context
    }
  };

  return (
    <section
      className="rounded-2xl border border-border bg-surface-elevated p-6 shadow-soft transition-all"
      data-testid="pairing-hero"
    >
      <div className="flex flex-col gap-6 md:flex-row md:items-center">
        {/* Left: QR Code Frame */}
        <div className="flex flex-col items-center">
          <div className="relative flex h-60 w-60 items-center justify-center rounded-2xl border border-border bg-white p-4 shadow-sm">
            {server.running && session ? (
              <>
                {session.qrSvgDataUri ? (
                  <img
                    src={session.qrSvgDataUri}
                    alt="AmrolDrop pairing QR code"
                    className={`h-full w-full select-none object-contain transition-opacity ${
                      isExpired ? "opacity-25 blur-[1px]" : "opacity-100"
                    }`}
                  />
                ) : session.qrSvg ? (
                  <div
                    className={`h-full w-full [&>svg]:h-full [&>svg]:w-full ${
                      isExpired ? "opacity-25 blur-[1px]" : "opacity-100"
                    }`}
                    dangerouslySetInnerHTML={{ __html: session.qrSvg }}
                  />
                ) : (
                  <QrCode className="h-24 w-24 text-slate-300" />
                )}

                {isExpired && (
                  <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 rounded-2xl bg-slate-900/55 p-4 text-center backdrop-blur-[2px]">
                    <span className="text-xs font-semibold text-white">Pairing session expired</span>
                    <button
                      type="button"
                      onClick={onRegenerateSession}
                      disabled={busyAction === "regenerateSession"}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white shadow hover:bg-accent-hover"
                    >
                      <RefreshCw className="h-3.5 w-3.5" />
                      <span>Regenerate QR</span>
                    </button>
                  </div>
                )}
              </>
            ) : (
              <div className="flex flex-col items-center gap-3 text-center">
                <div className="flex h-12 w-12 items-center justify-center rounded-xl bg-slate-100 text-slate-500">
                  <QrCode className="h-6 w-6" />
                </div>
                <div>
                  <p className="text-xs font-medium text-slate-800">Server is stopped</p>
                  <p className="mt-0.5 text-[11px] text-slate-500">
                    Start the local server to generate a one-time pairing QR code.
                  </p>
                </div>
                <button
                  type="button"
                  onClick={onStartServer}
                  disabled={busyAction === "startServer"}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3.5 py-1.5 text-xs font-medium text-white transition-colors hover:bg-accent-hover disabled:opacity-50"
                >
                  <span>{busyAction === "startServer" ? "Starting…" : "Start Server & QR"}</span>
                </button>
              </div>
            )}
          </div>

          {server.running && session && (
            <div className="mt-3 flex items-center gap-2">
              <span
                className={`rounded-full border px-2.5 py-0.5 font-mono text-[11px] font-medium ${
                  isExpired
                    ? "border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300"
                    : "border-border bg-surface text-ink-muted"
                }`}
                data-testid="qr-countdown"
              >
                {isExpired ? "Expired" : `Expires in ${countdown.label}`}
              </span>

              <button
                type="button"
                onClick={onRegenerateSession}
                disabled={busyAction === "regenerateSession"}
                className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface px-2.5 py-1 text-[11px] font-medium text-ink transition-colors hover:bg-surface-subtle disabled:opacity-50"
              >
                <RefreshCw
                  className={`h-3 w-3 ${busyAction === "regenerateSession" ? "animate-spin" : ""}`}
                />
                <span>Regenerate</span>
              </button>
            </div>
          )}
        </div>

        {/* Right: Instructions & Security Summary */}
        <div className="flex-1 space-y-4">
          <div className="flex items-start justify-between gap-3">
            <div>
              <h2 className="text-lg font-semibold tracking-tight text-ink">
                {isOverlayForConnected
                  ? "Pair another Android device"
                  : "Pair your Android phone"}
              </h2>
              <p className="mt-1 text-sm text-ink-muted">
                Direct, private transfer over your Windows Mobile Hotspot with pinned TLS encryption.
              </p>
            </div>

            {isOverlayForConnected && onCloseQr && (
              <button
                type="button"
                onClick={onCloseQr}
                className="shrink-0 rounded-lg border border-border bg-surface px-3 py-1.5 text-xs font-medium text-ink-muted hover:bg-surface-subtle hover:text-ink"
              >
                Hide QR
              </button>
            )}
          </div>

          <ol className="space-y-2.5 text-sm text-ink">
            <li className="flex items-start gap-2.5">
              <span className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-accent-soft text-[11px] font-semibold text-accent">
                1
              </span>
              <span className="text-ink-muted">
                Turn on <strong className="font-medium text-ink">Windows Mobile Hotspot</strong>{" "}
                above and connect your Android phone to its Wi-Fi network.
              </span>
            </li>
            <li className="flex items-start gap-2.5">
              <span className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-accent-soft text-[11px] font-semibold text-accent">
                2
              </span>
              <span className="text-ink-muted">
                Open <strong className="font-medium text-ink">AmrolDrop</strong> on Android and tap{" "}
                <strong className="font-medium text-ink">Scan QR Code</strong>.
              </span>
            </li>
            <li className="flex items-start gap-2.5">
              <span className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-accent-soft text-[11px] font-semibold text-accent">
                3
              </span>
              <span className="text-ink-muted">
                Once paired, drag and drop files here or send directly from your phone.
              </span>
            </li>
          </ol>

          {server.running && session && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border bg-surface px-3.5 py-2.5 text-xs">
              <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-ink-muted">
                <span className="inline-flex items-center gap-1.5">
                  <Smartphone className="h-3.5 w-3.5 text-accent" />
                  <span className="font-mono text-ink">
                    {session.host}:{session.port}
                  </span>
                </span>
                <span className="inline-flex items-center gap-1.5" title={session.fingerprint}>
                  <Shield className="h-3.5 w-3.5 text-emerald-500" />
                  <span>TLS SHA-256:</span>
                  <span className="font-mono text-ink">
                    {formatFingerprintShort(session.fingerprint)}
                  </span>
                </span>
              </div>

              <button
                type="button"
                onClick={handleCopyPayload}
                className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium text-ink-muted transition-colors hover:bg-surface-subtle hover:text-ink"
                title="Copy pairing JSON payload"
              >
                {copiedPayload ? (
                  <>
                    <Check className="h-3 w-3 text-emerald-500" />
                    <span>Copied</span>
                  </>
                ) : (
                  <>
                    <Copy className="h-3 w-3" />
                    <span>Copy payload</span>
                  </>
                )}
              </button>
            </div>
          )}
        </div>
      </div>
    </section>
  );
};
