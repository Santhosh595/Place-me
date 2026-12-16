export interface ProgressSample {
  t: number;
  pct: number;
}

export declare const ETA_WINDOW_MS: number;
export declare const ETA_MAX_MS: number;
export declare const ASSUMED_NETWORK_BYTES: number;

export declare function estimateRemainingMs(
  samples: ProgressSample[],
  networkBps?: number,
  now?: number,
): number | null;

export declare function formatEta(ms: number | null | undefined): string;
export declare function formatSpeed(bps: number | undefined): string;
