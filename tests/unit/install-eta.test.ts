import { describe, expect, it } from "vitest";
import {
  ASSUMED_NETWORK_BYTES,
  ETA_MAX_MS,
  estimateRemainingMs,
  formatEta,
  formatSpeed,
} from "../../scripts/install-eta.mjs";

const NOW = 1_700_000_000_000;

describe("estimateRemainingMs", () => {
  it("returns null until there is a signal to estimate from", () => {
    expect(estimateRemainingMs([], 0, NOW)).toBeNull();
    expect(estimateRemainingMs([{ t: NOW, pct: 0.2 }], 0, NOW)).toBeNull();
  });

  it("returns zero once the install is complete", () => {
    expect(estimateRemainingMs([{ t: NOW, pct: 1 }], 0, NOW)).toBe(0);
  });

  it("projects the remaining time from the observed progress rate", () => {
    const samples = [
      { t: NOW - 10_000, pct: 0.2 },
      { t: NOW, pct: 0.3 },
    ];
    expect(estimateRemainingMs(samples, 0, NOW)).toBe(70_000);
  });

  it("scales the estimate with the measured network speed", () => {
    const samples = [{ t: NOW - 1_000, pct: 0.2 }];
    const fast = estimateRemainingMs(samples, 10 * 1024 * 1024, NOW);
    const slow = estimateRemainingMs(samples, 1 * 1024 * 1024, NOW);
    expect(fast).not.toBeNull();
    expect(slow).not.toBeNull();
    expect(fast!).toBeLessThan(slow!);
  });

  it("reacts to a slowdown in the recent window", () => {
    const base = [
      { t: NOW - 120_000, pct: 0.1 },
      { t: NOW - 60_000, pct: 0.5 },
    ];
    const steady = estimateRemainingMs(base, 0, NOW);
    const stalled = estimateRemainingMs(
      [...base, { t: NOW, pct: 0.51 }],
      0,
      NOW,
    );
    expect(stalled!).toBeGreaterThan(steady!);
  });

  it("ignores invalid samples and treats a finished sample as complete", () => {
    const bad = [
      { t: Number.NaN, pct: 0.2 },
      { t: NOW - 1_000, pct: 1.5 },
    ];
    expect(estimateRemainingMs(bad, 0, NOW)).toBe(0);
  });

  it("caps runaway estimates", () => {
    expect(estimateRemainingMs([{ t: NOW, pct: 0.0001 }], 1, NOW)).toBe(
      ETA_MAX_MS,
    );
  });

  it("derives the fallback rate from the assumed download size", () => {
    const samples = [{ t: NOW - 1_000, pct: 0 }];
    const bps = 1024 * 1024;
    const expected = Math.round(
      ((1 - 0) / (bps / ASSUMED_NETWORK_BYTES)) * 1000,
    );
    expect(estimateRemainingMs(samples, bps, NOW)).toBe(expected);
  });
});

describe("formatEta", () => {
  it("formats seconds, minutes and hours", () => {
    expect(formatEta(9_000)).toBe("~9s left");
    expect(formatEta(125_000)).toBe("~2m 05s left");
    expect(formatEta(3_660_000)).toBe("~1h 01m left");
  });

  it("falls back to an honest placeholder", () => {
    expect(formatEta(null)).toBe("estimating…");
    expect(formatEta(Number.NaN)).toBe("estimating…");
  });
});

describe("formatSpeed", () => {
  it("uses MB/s and KB/s appropriately", () => {
    expect(formatSpeed(2 * 1024 * 1024)).toBe("2.0 MB/s");
    expect(formatSpeed(512 * 1024)).toBe("512 KB/s");
  });

  it("is empty when the speed is unknown", () => {
    expect(formatSpeed(0)).toBe("");
    expect(formatSpeed(undefined)).toBe("");
  });
});
