export const PRIVATE_SITES = [
  {
    id: "linkedin",
    label: "LinkedIn",
    hosts: ["www.linkedin.com", "linkedin.com"],
    startUrl: "https://www.linkedin.com/login",
  },
  {
    id: "x",
    label: "X",
    hosts: ["x.com", "www.x.com", "twitter.com", "www.twitter.com"],
    startUrl: "https://x.com/i/flow/login",
  },
];

export const PRIVATE_ACTIONS = ["read", "navigate", "click", "type", "press", "scroll"];

const SENSITIVE =
  /(password|passcode|one.?time|otp|2fa|mfa|security.?code|ssn|social security|card.?number|cvv|cvc|routing|account.?number|api.?key|secret|token)/i;

function textOf(value, limit) {
  if (typeof value !== "string") return "";
  const text = value.trim();
  return text.length > limit ? text.slice(0, limit) : text;
}

export function privateSiteById(id) {
  return PRIVATE_SITES.find((site) => site.id === id);
}

export function privateSiteAllows(site, raw) {
  let url;
  try {
    url = new URL(raw);
  } catch {
    return false;
  }
  if (url.protocol !== "https:") return false;
  if (url.username || url.password) return false;
  const host = url.hostname.toLowerCase();
  return site.hosts.some((allowed) => host === allowed);
}

export function requirePrivateUrl(siteId, raw) {
  const site = privateSiteById(siteId);
  if (!site) throw new Error("unknown private-browser site");
  if (!privateSiteAllows(site, raw)) {
    throw new Error(`${site.label} did not allow that URL`);
  }
  return new URL(raw).href;
}

export function publicPrivateSites() {
  return PRIVATE_SITES.map(({ id, label, startUrl }) => ({ id, label, startUrl }));
}

export function isSensitiveTarget(text) {
  return SENSITIVE.test(typeof text === "string" ? text : "");
}

export function normalizePrivateAction(input) {
  const action = textOf(input?.action, 20).toLowerCase();
  if (!PRIVATE_ACTIONS.includes(action)) {
    throw new Error("unsupported private-browser action");
  }
  const reason = textOf(input?.reason, 200);
  if (action !== "read" && !reason) {
    throw new Error("a reason is required for every browser action");
  }
  const out = { action, reason };
  if (action === "navigate") {
    out.url = textOf(input?.url, 2048);
    if (!out.url) throw new Error("navigate needs a URL");
  }
  if (action === "click" || action === "type") {
    out.selector = textOf(input?.selector, 300);
    out.text = textOf(input?.text, 300);
    if (!out.selector && !out.text) throw new Error(`${action} needs a selector or text`);
  }
  if (action === "type") {
    if (typeof input?.value !== "string") throw new Error("type needs a value");
    if (input.value.length > 4000) throw new Error("type value is too long");
    out.value = input.value;
  }
  if (action === "press") {
    out.key = textOf(input?.key, 40);
    if (!out.key) throw new Error("press needs a key");
  }
  if (action === "scroll") {
    const amount = Number.isFinite(input?.amount) ? Math.trunc(input.amount) : 700;
    if (amount < -10000 || amount > 10000) throw new Error("scroll amount is out of range");
    out.amount = amount;
  }
  return out;
}

export function pendingActionView(pending) {
  if (!pending) return null;
  return {
    id: pending.id,
    action: pending.action,
    selector: pending.selector ?? null,
    text: pending.text ?? null,
    key: pending.key ?? null,
    url: pending.url ?? null,
    amount: pending.amount ?? null,
    valuePreview:
      typeof pending.value === "string"
        ? pending.value.length > 80
          ? `${pending.value.slice(0, 80)}…`
          : pending.value
        : null,
    reason: pending.reason,
    createdAt: new Date(pending.createdAt).toISOString(),
  };
}
