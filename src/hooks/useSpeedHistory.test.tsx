import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { useSpeedHistory } from "./useSpeedHistory";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("useSpeedHistory (4.11)", () => {
  it("starts as a flat 15-point window", () => {
    const { result } = renderHook(() => useSpeedHistory(0));
    expect(result.current).toHaveLength(15);
    expect(result.current.every((p) => p.speed === 0)).toBe(true);
  });

  it("samples on a fixed timer, not on every re-render", () => {
    const { result, rerender } = renderHook(({ s }) => useSpeedHistory(s), {
      initialProps: { s: 0 },
    });
    // many speed updates between ticks add no points
    for (let i = 1; i <= 20; i++) rerender({ s: i * 1024 * 1024 });
    expect(result.current.at(-1)?.speed).toBe(0);

    act(() => void vi.advanceTimersByTime(1000));
    expect(result.current).toHaveLength(15);
    expect(result.current.at(-1)?.speed).toBe(20); // latest value at the tick, in MB/s

    act(() => void vi.advanceTimersByTime(3000));
    const times = result.current.map((p) => p.time);
    expect(times.slice(-4)).toEqual([15, 16, 17, 18]); // evenly spaced ticks
  });

  it("stops sampling on unmount", () => {
    const { unmount } = renderHook(() => useSpeedHistory(0));
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
