// Network-speed-aware ETA for the first-install progress page.
//
// install.sh measures real download throughput with curl and publishes it as
// `networkBps` in install-progress.json. The page samples the progress it
// actually observes; the rate those samples advance at already reflects a
// slow (or fast) connection because the network-bound steps dominate the
// timeline. The measured throughput is blended in so the estimate reacts
// immediately instead of waiting for a step boundary.
//
// This file is the single source of truth: both progress servers inject it
// into their page, and the unit tests import the same functions.

export const ETA_WINDOW_MS = 90_000;
export const ETA_MAX_MS = 1_800_000;
export const ASSUMED_NETWORK_BYTES = 260 * 1024 * 1024;

/**
 * Estimate the milliseconds left in the install.
 * `samples` are `{ t: epochMs, pct: 0..1 }` observations taken while running.
 * Returns null when there is not enough signal to make an honest guess.
 */
export function estimateRemainingMs(samples, networkBps = 0, now = Date.now()) {
  const pts = Array.isArray(samples)
    ? samples
        .filter((s) => s && Number.isFinite(s.t) && Number.isFinite(s.pct))
        .slice()
        .sort((a, b) => a.t - b.t)
    : [];
  if (!pts.length) return null;

  const latest = pts[pts.length - 1];
  if (latest.pct >= 1) return 0;

  const contributions = [];
  const first = pts[0];
  if (latest.t > first.t && latest.pct > first.pct) {
    contributions.push({
      rate: (latest.pct - first.pct) / ((latest.t - first.t) / 1000),
      weight: 1,
    });
  }

  const cutoff = now - ETA_WINDOW_MS;
  let recent = null;
  for (let i = pts.length - 1; i >= 0; i--) {
    if (pts[i].t >= cutoff) recent = pts[i];
    else break;
  }
  if (recent && latest.t > recent.t && latest.pct > recent.pct) {
    contributions.push({
      rate: (latest.pct - recent.pct) / ((latest.t - recent.t) / 1000),
      weight: 2,
    });
  }

  const bps = Number.isFinite(networkBps) && networkBps > 0 ? networkBps : 0;
  if (bps > 0) {
    contributions.push({ rate: bps / ASSUMED_NETWORK_BYTES, weight: 1 });
  }

  if (!contributions.length) return null;
  let weighted = 0;
  let totalWeight = 0;
  for (const c of contributions) {
    if (!Number.isFinite(c.rate) || c.rate <= 0) continue;
    weighted += c.rate * c.weight;
    totalWeight += c.weight;
  }
  if (totalWeight === 0) return null;

  const rate = weighted / totalWeight;
  const remaining = ((1 - latest.pct) / rate) * 1000;
  if (!Number.isFinite(remaining) || remaining < 0) return null;
  return Math.min(ETA_MAX_MS, Math.round(remaining / 1000) * 1000);
}

export function formatEta(ms) {
  if (ms == null || !Number.isFinite(ms)) return "estimating…";
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 60) return `~${s}s left`;
  const m = Math.floor(s / 60);
  if (m < 60) return `~${m}m ${String(s % 60).padStart(2, "0")}s left`;
  return `~${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m left`;
}

export function formatSpeed(bps) {
  if (!Number.isFinite(bps) || bps <= 0) return "";
  if (bps >= 1024 * 1024) return `${(bps / (1024 * 1024)).toFixed(1)} MB/s`;
  return `${Math.max(1, Math.round(bps / 1024))} KB/s`;
}

globalThis.__placeMeEta = { estimateRemainingMs, formatEta, formatSpeed };
