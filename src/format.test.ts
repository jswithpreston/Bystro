import { describe, expect, it } from "vitest";
import { formatETA, formatSize } from "./format";

describe("formatSize", () => {
  it("formats common sizes", () => {
    expect(formatSize(0)).toBe("0 B");
    expect(formatSize(1)).toBe("1 B");
    expect(formatSize(1536)).toBe("1.5 KB");
    expect(formatSize(1024 * 1024)).toBe("1 MB");
    expect(formatSize(5 * 1024 ** 3)).toBe("5 GB");
  });
  it("never indexes out of range or prints NaN", () => {
    expect(formatSize(-5)).toBe("0 B");
    expect(formatSize(NaN)).toBe("0 B");
    expect(formatSize(Infinity)).toBe("0 B");
    expect(formatSize(1024 ** 6)).toBe("1024 PB");
    expect(formatSize(0.5)).toBe("0.5 B");
  });
});

describe("formatETA", () => {
  it("formats seconds, minutes and hours", () => {
    expect(formatETA(5)).toBe("5s");
    expect(formatETA(59.6)).toBe("1m 0s");
    expect(formatETA(125)).toBe("2m 5s");
    expect(formatETA(3900)).toBe("1h 5m");
  });
  it("treats unknown values as calculating", () => {
    for (const v of [0, -1, 9999, NaN, Infinity, null, undefined]) {
      expect(formatETA(v)).toBe("Calculating...");
    }
  });
});
