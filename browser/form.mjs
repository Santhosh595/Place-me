const SENSITIVE =
  /(gender|sex|race|ethnic|veteran|disabilit|pronoun|sexual|orient|religio|ssn|social security|date of birth|dob|salary|compensation|visa|sponsor|citizenship|nationality|criminal|background check|polygraph|genetic|health)/i;

const COVER = /cover.?letter/i;

const FIRST = /(first.?name|given.?name|forename|\bfname\b)/i;
const LAST = /(last.?name|family.?name|surname|\blname\b)/i;
const FULL = /^(full.?name|your.?name|legal.?name|candidate.?name|name)$/i;
const EMAIL = /(e-?mail|email.?address)/i;
const PHONE = /(phone|mobile|telephone|contact.?number|\btel\b)/i;
const LINKEDIN = /linkedin/i;
const GITHUB = /github/i;
const WEBSITE = /(portfolio|personal.?site|website|web.?page|\burl\b)/i;
const SCHOLAR = /scholar/i;
const LOCATION = /(location|city|town|where.*(based|live)|current.?city)/i;
const COMPANY = /^(current\s+)?(company|employer)$/i;
const RESUME = /(resume|cv|curriculum)/i;

const IGNORED_TYPES = new Set([
  "hidden",
  "password",
  "submit",
  "button",
  "image",
  "reset",
  "search",
  "checkbox",
  "radio",
  "range",
  "color",
  "date",
  "datetime-local",
  "month",
  "week",
  "time",
  "number",
]);

function textOf(value) {
  return typeof value === "string" ? value.trim() : "";
}

function haystack(control) {
  return [
    control.label,
    control.aria,
    control.placeholder,
    control.name,
    control.id,
    control.autocomplete,
  ]
    .map(textOf)
    .join(" ")
    .replace(/\s+/g, " ")
    .trim();
}

export function classifyControl(control) {
  const type = textOf(control.type).toLowerCase();
  if (IGNORED_TYPES.has(type)) return "ignore";
  const text = haystack(control);
  if (SENSITIVE.test(text)) return "sensitive";
  if (COVER.test(text)) return "coverLetter";
  if (type === "file") return RESUME.test(text) ? "resume" : "manual";

  const auto = textOf(control.autocomplete).toLowerCase();
  if (auto === "given-name") return "firstName";
  if (auto === "family-name") return "lastName";
  if (auto === "name") return "fullName";
  if (auto === "email") return "email";
  if (auto === "tel" || auto === "tel-national") return "phone";
  if (auto === "url") return "website";
  if (auto === "organization") return "company";

  if (EMAIL.test(text) || type === "email") return "email";
  if (PHONE.test(text) || type === "tel") return "phone";
  if (FIRST.test(text)) return "firstName";
  if (LAST.test(text)) return "lastName";
  if (LINKEDIN.test(text)) return "linkedin";
  if (GITHUB.test(text)) return "github";
  if (SCHOLAR.test(text)) return "manual";
  if (WEBSITE.test(text) && !LINKEDIN.test(text) && !GITHUB.test(text)) return "website";
  if (LOCATION.test(text)) return "location";
  if (COMPANY.test(text)) return "company";
  if (FULL.test(text)) return "fullName";
  return "manual";
}

function optionMatches(control, value) {
  const wanted = value.toLowerCase();
  const options = Array.isArray(control.options) ? control.options : [];
  const exact = options.find((option) => textOf(option.label).toLowerCase() === wanted);
  if (exact) return exact.value;
  const partial = options.find((option) => textOf(option.label).toLowerCase().includes(wanted));
  return partial ? partial.value : null;
}

export function planProfile(controls, profile) {
  const fills = [];
  const files = [];
  const manual = [];
  const sensitive = [];
  const used = new Set();
  let filePosition = 0;

  for (const control of controls) {
    const fileOrdinal = control.type === "file" ? filePosition++ : undefined;
    if (!control.visible || control.disabled || control.readOnly) continue;
    const target = {
      index: control.index,
      tag: control.tag,
      type: control.type,
      id: control.id,
      name: control.name,
    };
    const key = classifyControl(control);
    const label =
      textOf(control.label) ||
      textOf(control.aria) ||
      textOf(control.placeholder) ||
      textOf(control.name) ||
      textOf(control.id) ||
      `field ${control.index + 1}`;

    if (key === "ignore") continue;
    if (key === "sensitive") {
      sensitive.push({ index: control.index, label, required: Boolean(control.required) });
      continue;
    }
    if (key === "resume") {
      if (profile.resumePath) files.push({ ...target, filePosition: fileOrdinal, key, label });
      else if (control.required) manual.push({ index: control.index, label, reason: "no resume file" });
      continue;
    }

    const value = textOf(profile[key]);
    if (!value) {
      if (control.required) manual.push({ index: control.index, label, reason: "not in your profile" });
      continue;
    }
    if (control.tag === "SELECT") {
      const option = optionMatches(control, value);
      if (!option) {
        if (control.required) manual.push({ index: control.index, label, reason: "no matching option" });
        continue;
      }
      fills.push({ ...target, key, label, value: option, select: true });
      used.add(key);
      continue;
    }
    fills.push({ ...target, key, label, value, select: false });
    used.add(key);
  }

  return { fills, files, manual, sensitive, used: [...used] };
}

export async function describePage(page) {
  return page.evaluate(() => {
    const visible = (el) => {
      const style = window.getComputedStyle(el);
      if (style.display === "none" || style.visibility === "hidden" || style.opacity === "0") {
        return false;
      }
      const rect = el.getBoundingClientRect();
      return rect.width > 0 && rect.height > 0;
    };
    const labelOf = (el) => {
      if (el.labels && el.labels.length > 0) {
        return Array.from(el.labels)
          .map((label) => label.innerText)
          .join(" ")
          .trim();
      }
      const id = el.getAttribute("aria-labelledby");
      if (id) {
        const node = document.getElementById(id);
        if (node) return node.innerText.trim();
      }
      return "";
    };
    const controls = Array.from(document.querySelectorAll("input, textarea, select")).map(
      (el, index) => ({
        index,
        tag: el.tagName,
        type: (el.getAttribute("type") || "").toLowerCase(),
        name: el.getAttribute("name") || "",
        id: el.getAttribute("id") || "",
        placeholder: el.getAttribute("placeholder") || "",
        aria: el.getAttribute("aria-label") || "",
        autocomplete: el.getAttribute("autocomplete") || "",
        label: labelOf(el),
        required: Boolean(el.required) || el.getAttribute("aria-required") === "true",
        disabled: Boolean(el.disabled),
        readOnly: Boolean(el.readOnly),
        visible: visible(el),
        options:
          el.tagName === "SELECT"
            ? Array.from(el.options).map((option) => ({
                value: option.value,
                label: option.textContent || "",
              }))
            : [],
      }),
    );
    const body = document.body ? document.body.innerText.slice(0, 20000) : "";
    return { controls, body, title: document.title, url: location.href };
  });
}

export function detectUnavailable(pageState, status) {
  if (typeof status === "number" && status >= 400) return `the page returned HTTP ${status}`;
  const text = `${pageState.url}\n${pageState.title}`.toLowerCase();
  const signals = [
    "404",
    "not found",
    "no longer accepting applications",
    "position is closed",
    "job posting is no longer",
    "this job has expired",
  ];
  return signals.find((signal) => text.includes(signal)) || null;
}

export function detectChallenge(pageState) {
  const text = `${pageState.url}\n${pageState.title}\n${pageState.body}`.toLowerCase();
  const signals = [
    "verify you are human",
    "checking your browser",
    "unusual traffic",
    "complete the captcha",
    "access denied",
    "cf-challenge",
    "challenge-form",
    "just a moment",
  ];
  return signals.find((signal) => text.includes(signal)) || null;
}

function fieldLocator(page, control, filePosition) {
  const tag = String(control.tag || "input").toLowerCase();
  if (control.type === "file") {
    return page.locator('input[type="file"]').nth(filePosition ?? 0);
  }
  if (control.id) {
    return page.locator(`${tag}[id=${JSON.stringify(control.id)}]`).first();
  }
  if (control.name) {
    return page.locator(`${tag}[name=${JSON.stringify(control.name)}]`).first();
  }
  return page.locator("input, textarea, select").nth(control.index);
}

export async function fillPlan(page, plan, resumePath) {
  const filled = [];
  const failed = [];
  for (const fill of plan.fills) {
    const control = fieldLocator(page, fill);
    try {
      if (fill.select) await control.selectOption(fill.value);
      else await control.fill(fill.value);
      filled.push(fill.label);
    } catch (error) {
      failed.push({ label: fill.label, reason: String(error.message || error).slice(0, 200) });
    }
  }
  for (const file of plan.files) {
    if (!resumePath) continue;
    try {
      await fieldLocator(page, file, file.filePosition).setInputFiles(resumePath);
      filled.push(file.label);
    } catch (error) {
      failed.push({ label: file.label, reason: String(error.message || error).slice(0, 200) });
    }
  }
  return { filled, failed };
}

export async function missingRequired(page, controls) {
  const missing = [];
  let filePosition = 0;
  for (const control of controls) {
    const fileOrdinal = control.type === "file" ? filePosition++ : undefined;
    if (!control.visible || control.disabled || control.readOnly || !control.required) continue;
    if (control.type === "hidden") continue;
    const locator = fieldLocator(page, control, fileOrdinal);
    try {
      const empty =
        control.type === "file"
          ? (await locator.evaluate((el) => el.files?.length ?? 0)) === 0
          : control.type === "checkbox" || control.type === "radio"
            ? !(await locator.isChecked())
            : !textOf(String(await locator.inputValue()));
      if (empty) {
        missing.push({
          label:
            textOf(control.label) ||
            textOf(control.aria) ||
            textOf(control.placeholder) ||
            textOf(control.name) ||
            `field ${control.index + 1}`,
        });
      }
    } catch {
      /* a control that vanished after fill is not a required field */
    }
  }
  return missing;
}

export async function findSubmit(page) {
  const candidates = page.locator('button, input[type="submit"], input[type="button"]');
  const count = await candidates.count();
  let best = null;
  for (let i = 0; i < count; i += 1) {
    const candidate = candidates.nth(i);
    if (!(await candidate.isVisible()) || !(await candidate.isEnabled())) continue;
    const text = textOf(
      await candidate.evaluate((el) =>
        el.tagName === "INPUT" ? el.value : el.innerText || el.textContent || "",
      ),
    ).toLowerCase();
    if (!text) continue;
    if (/(save|cancel|back|previous|delete|withdraw|login|sign in|linkedin)/i.test(text)) continue;
    const score =
      text === "submit application"
        ? 100
        : text === "submit"
          ? 90
          : text === "send application"
            ? 85
            : text === "apply"
              ? 70
              : /submit|send application/.test(text)
                ? 60
                : /apply/.test(text)
                  ? 40
                  : 0;
    if (score > (best?.score ?? 0)) best = { locator: candidate, text, score };
  }
  return best && best.score >= 60 ? best : null;
}

export function confirmText(pageState) {
  const text = `${pageState.url}\n${pageState.title}\n${pageState.body}`.toLowerCase();
  return [
    "thank you for applying",
    "application submitted",
    "application received",
    "we have received your application",
    "we've received your application",
    "successfully submitted",
    "your application was sent",
  ].find((signal) => text.includes(signal)) || null;
}

export function isPrivateHost(hostname) {
  const host = hostname.toLowerCase().replace(/^\[|\]$/g, "").replace(/\.$/, "");
  if (!host) return true;
  if (host === "localhost" || host.endsWith(".localhost")) return true;
  if (host.endsWith(".local") || host.endsWith(".internal")) return true;
  if (host.includes(":")) {
    return (
      host === "::" ||
      host === "::1" ||
      host.startsWith("::ffff:") ||
      host.startsWith("64:ff9b:") ||
      host.startsWith("2001:0:") ||
      host.startsWith("2001:db8:") ||
      host.startsWith("2002:") ||
      /^f[cd][0-9a-f]{2}:/.test(host) ||
      /^fe[89ab][0-9a-f]:/.test(host)
    );
  }
  const parts = host.split(".").map(Number);
  if (parts.length !== 4 || parts.some((part) => !Number.isInteger(part) || part < 0 || part > 255)) {
    return false;
  }
  const [a, b, c] = parts;
  return (
    a === 0 ||
    a === 10 ||
    a === 127 ||
    (a === 100 && b >= 64 && b <= 127) ||
    (a === 169 && b === 254) ||
    (a === 172 && b >= 16 && b <= 31) ||
    (a === 192 && b === 168) ||
    (a === 198 && (b === 18 || b === 19)) ||
    (a === 192 && b === 0 && (c === 0 || c === 2)) ||
    (a === 198 && b === 51 && c === 100) ||
    (a === 203 && b === 0 && c === 113) ||
    a >= 224
  );
}

const resolved = new Map();

async function resolvePublic(host) {
  const now = Date.now();
  const cached = resolved.get(host);
  if (cached && cached.until > now) return cached.ok;
  let ok = false;
  try {
    const { lookup } = await import("node:dns/promises");
    const addresses = await lookup(host, { all: true, verbatim: true });
    ok = addresses.length > 0 && addresses.every((item) => !isPrivateHost(item.address));
  } catch {
    ok = false;
  }
  resolved.set(host, { ok, until: now + 60_000 });
  return ok;
}

export async function guardRequests(context, site) {
  await context.route("**/*", async (route) => {
    try {
      const request = route.request();
      const url = new URL(request.url());
      if (!["http:", "https:", "data:", "blob:"].includes(url.protocol)) {
        return await route.abort();
      }
      if (url.protocol === "data:" || url.protocol === "blob:") return await route.continue();
      if (isPrivateHost(url.hostname)) return await route.abort();
      const host = url.hostname.toLowerCase();
      const dotted = host.includes(".") && !/^\d+(\.\d+){3}$/.test(host);
      if (dotted) {
        const addresses = await resolvePublic(host);
        if (!addresses) return await route.abort();
      }
      if (request.isNavigationRequest()) {
        if (url.protocol !== "https:") return await route.abort();
        const allowed = site.hosts.some(
          (candidate) => host === candidate || (site.wildcard && host.endsWith(`.${candidate}`)),
        );
        if (!allowed) return await route.abort();
      }
      return await route.continue();
    } catch {
      return route.abort();
    }
  });
}
