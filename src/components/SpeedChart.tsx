import React, { useEffect, useState } from "react";
import { Activity } from "lucide-react";
import { formatSpeed } from "../utils/format";

interface SpeedChartProps {
  currentBytesPerSec: number;
  speedLimitMbPerSec?: number;
  hasActiveTransfers: boolean;
}

const MAX_SAMPLES = 45;

export const SpeedChart: React.FC<SpeedChartProps> = ({
  currentBytesPerSec,
  speedLimitMbPerSec = 0,
  hasActiveTransfers,
}) => {
  const [samples, setSamples] = useState<number[]>(() => Array(MAX_SAMPLES).fill(0));

  useEffect(() => {
    const id = window.setInterval(() => {
      setSamples((prev) => [...prev.slice(1), Math.max(0, currentBytesPerSec)]);
    }, 1000);
    return () => window.clearInterval(id);
  }, [currentBytesPerSec]);

  const peak = Math.max(...samples, currentBytesPerSec, 1024 * 1024);
  const width = 360;
  const height = 64;

  const points = samples
    .map((v, i) => {
      const x = (i / (MAX_SAMPLES - 1)) * width;
      const y = height - Math.min(1, v / peak) * (height - 8) - 4;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");

  const areaPoints = `0,${height} ${points} ${width},${height}`;

  if (!hasActiveTransfers && samples.every((s) => s === 0)) {
    return null;
  }

  return (
    <div
      data-testid="speed-chart"
      className="rounded-xl border border-border bg-surface p-3"
    >
      <div className="mb-1.5 flex items-center justify-between text-xs">
        <div className="flex items-center gap-1.5 font-medium text-ink">
          <Activity className="h-3.5 w-3.5 text-accent" />
          <span>Live Throughput (45s)</span>
        </div>
        <div className="flex items-center gap-2 font-mono text-[11px] text-ink-muted">
          <span className="font-semibold text-ink">{formatSpeed(currentBytesPerSec)}</span>
          {speedLimitMbPerSec > 0 && (
            <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-700 dark:text-amber-300">
              Cap: {speedLimitMbPerSec} MB/s
            </span>
          )}
        </div>
      </div>

      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="h-16 w-full overflow-visible"
        role="img"
        aria-label="Real-time transfer speed chart"
      >
        <defs>
          <linearGradient id="amrolSpeedGrad" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="currentColor" stopOpacity="0.28" />
            <stop offset="100%" stopColor="currentColor" stopOpacity="0.02" />
          </linearGradient>
        </defs>
        <polygon points={areaPoints} fill="url(#amrolSpeedGrad)" className="text-accent" />
        <polyline
          points={points}
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinejoin="round"
          className="text-accent"
        />
      </svg>
    </div>
  );
};
