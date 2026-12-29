import { useEffect, useRef, useState } from "react";

export interface SpeedPoint {
  time: number;
  speed: number;
}

const WINDOW = 15;

/**
 * Rolling window of the last 15 throughput samples (MB/s), sampled on a fixed timer so the
 * chart's x-axis is evenly spaced regardless of how often the engine pushes progress events.
 */
export function useSpeedHistory(totalSpeedBytes: number, intervalMs = 1000): SpeedPoint[] {
  const [history, setHistory] = useState<SpeedPoint[]>(() =>
    Array.from({ length: WINDOW }, (_, i) => ({ time: i, speed: 0 }))
  );
  const latest = useRef(totalSpeedBytes);
  latest.current = totalSpeedBytes;
  const tick = useRef(WINDOW);

  useEffect(() => {
    const id = setInterval(() => {
      const mb = latest.current / 1024 / 1024;
      setHistory((prev) => [
        ...prev.slice(1),
        { time: tick.current++, speed: parseFloat(mb.toFixed(2)) },
      ]);
    }, intervalMs);
    return () => clearInterval(id);
  }, [intervalMs]);

  return history;
}
