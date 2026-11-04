import http from "node:http";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";
import { chromePath } from "./chrome.mjs";
import { Vault } from "./vault.mjs";
import { SITES, publicSites, requireSiteUrl, siteById } from "./sites.mjs";
import {
  PRIVATE_SITES,
  isSensitiveTarget,
  normalizePrivateAction,
  pendingActionView,
  privateSiteAllows,
  privateSiteById,
  publicPrivateSites,
  requirePrivateUrl,
} from "./private.mjs";
import {
  confirmText,
  describePage,
  detectChallenge,
  detectUnavailable,
  fillPlan,
  findSubmit,
  guardRequests,
  missingRequired,
  planProfile,
} from "./form.mjs";

const TOKEN = process.env.CAREER_OS_BROWSER_TOKEN || "";
if (TOKEN.length < 32) {
  process.stderr.write("browser worker: missing token\n");
  process.exit(2);
}

const DATA_DIR = path.resolve(process.env.CAREER_OS_DATA_DIR || path.join(os.homedir(), ".local", "share", "career-os"));
const BROWSER_DIR = path.join(DATA_DIR, "browser");
const PROFILE_DIR = path.join(BROWSER_DIR, "profiles");
const SHOT_DIR = path.join(BROWSER_DIR, "shots");
const RESUME_DIR = path.join(BROWSER_DIR, "resumes");
const AUDIT_FILE = path.join(BROWSER_DIR, "audit.jsonl");
const HEADLESS = process.env.CAREER_OS_BROWSER_HEADLESS === "1";
const MAX_BODY = 512 * 1024;
const DRAFT_TTL_MS = 30 * 60 * 1000;
const PRIVATE_RUN_TTL_MS = 30 * 60 * 1000;

for (const dir of [BROWSER_DIR, PROFILE_DIR, SHOT_DIR, RESUME_DIR]) {
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  try {
    fs.chmodSync(dir, 0o700);
  } catch {
    /* best effort */
  }
}

const vault = new Vault(DATA_DIR);
const drafts = new Map();
const logins = new Map();
const privateRuns = new Map();
const privateLogins = new Map();
const running = new Set();

function safeOrigin(raw) {
  try {
    const url = new URL(raw);
    return `${url.protocol}//${url.host}${url.pathname}`;
  } catch {
    return "";
  }
}

function audit(event, details = {}) {
  const line = JSON.stringify({
    at: new Date().toISOString(),
    event,
    ...details,
  });
  try {
    fs.appendFileSync(AUDIT_FILE, `${line}\n`, { mode: 0o600 });
  } catch {
    /* audit failure must not take the worker down */
  }
}

function json(res, status, value) {
  const body = JSON.stringify(value);
  res.writeHead(status, {
    "content-type": "application/json; charset=utf-8",
    "cache-control": "no-store",
    "content-length": Buffer.byteLength(body),
  });
  res.end(body);
}

function fail(res, status, message) {
  json(res, status, { error: { message } });
}

async function bodyOf(req) {
  return new Promise((resolve, reject) => {
    let size = 0;
    const chunks = [];
    req.on("data", (chunk) => {
      size += chunk.length;
      if (size > MAX_BODY) {
        reject(new Error("request body too large"));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on("end", () => {
      try {
        resolve(chunks.length ? JSON.parse(Buffer.concat(chunks).toString("utf8")) : {});
      } catch {
        reject(new Error("request body is not JSON"));
      }
    });
    req.on("error", reject);
  });
}

function tokenOk(req) {
  const header = req.headers["x-career-os-token"];
  const given = Buffer.from(typeof header === "string" ? header : "", "utf8");
  const expected = Buffer.from(TOKEN, "utf8");
  if (given.length !== expected.length) return false;
  return crypto.timingSafeEqual(given, expected);
}

async function launch(site, storageState) {
  const userDataDir = fs.mkdtempSync(path.join(PROFILE_DIR, "run-"));
  const options = {
    headless: HEADLESS,
    acceptDownloads: false,
    permissions: [],
    serviceWorkers: "block",
    viewport: { width: 1280, height: 900 },
    locale: "en-US",
  };
  const executablePath = chromePath();
  if (executablePath) options.executablePath = executablePath;
  if (storageState) options.storageState = storageState;
  const context = await chromium.launchPersistentContext(userDataDir, options);
  await guardRequests(context, site);
  const item = { context, userDataDir };
  running.add(item);
  return item;
}

async function close(item) {
  running.delete(item);
  try {
    await item.context.close();
  } catch {
    /* already closed */
  }
  try {
    fs.rmSync(item.userDataDir, { recursive: true, force: true });
  } catch {
    /* best effort */
  }
}

async function navigate(page, url) {
  const response = await page.goto(url, { waitUntil: "domcontentloaded", timeout: 45000 });
  await page.waitForTimeout(1200);
  return response;
}

function sessionFor(site) {
  try {
    return vault.load(site);
  } catch {
    return undefined;
  }
}

async function shot(page, name) {
  try {
    await page.evaluate(() => window.scrollTo(0, 0)).catch(() => {});
    const file = path.join(SHOT_DIR, `${name}.jpg`);
    await page.screenshot({ path: file, type: "jpeg", quality: 72, fullPage: true, animations: "disabled" });
    try {
      fs.chmodSync(file, 0o600);
    } catch {
      /* best effort */
    }
    return `/screenshots/${name}.jpg`;
  } catch {
    return null;
  }
}

function resumePathFor(raw) {
  if (typeof raw !== "string" || !raw) return undefined;
  const resolved = path.resolve(raw);
  const root = path.resolve(RESUME_DIR) + path.sep;
  if (!resolved.startsWith(root)) throw new Error("resume path is outside the resume directory");
  if (!fs.existsSync(resolved)) throw new Error("resume file is missing");
  return resolved;
}

async function closeDraft(draft) {
  if (!draft) return;
  if (draft.timer) clearTimeout(draft.timer);
  drafts.delete(draft.id);
  if (draft.browser) await close(draft.browser);
  draft.browser = null;
  draft.page = null;
}

function armExpiry(draft) {
  draft.timer = setTimeout(() => {
    closeDraft(draft).catch(() => {});
  }, Math.max(1000, draft.expiresAt - Date.now()));
  draft.timer.unref?.();
}

function trimDrafts() {
  const open = [...drafts.values()].filter((draft) => draft.browser && draft.status === "prepared");
  while (open.length >= 2) {
    const oldest = open.shift();
    closeDraft(oldest).catch(() => {});
  }
}

async function prepare(input) {
  const site = siteById(input.site);
  if (!site) throw new Error("unknown site");
  const url = requireSiteUrl(site.id, input.url);
  const fields = input.fields && typeof input.fields === "object" ? input.fields : {};
  fields.resumePath = resumePathFor(input.resumePath);
  const state = sessionFor(site.id);
  const browser = await launch(site, state);
  try {
    const page = browser.context.pages()[0] || (await browser.context.newPage());
    const response = await navigate(page, url);
    const finalUrl = page.url();
    if (!requireSiteUrl(site.id, finalUrl)) throw new Error("the page redirected outside the connected site");
    const pageState = await describePage(page);
    const usable = pageState.controls.filter(
      (control) => control.visible && !control.disabled && !["hidden", "submit", "button"].includes(control.type),
    );
    if (usable.length === 0) throw new Error("no application form was found at that URL");
    const unavailable = detectUnavailable(pageState, response?.status());
    if (unavailable) throw new Error(`the application page is not available (${unavailable})`);
    const challenge = detectChallenge(pageState);
    if (challenge) {
      const screenshot = await shot(page, crypto.randomUUID());
      audit("prepare-blocked", { site: site.id, ref: input.ref, reason: "challenge" });
      await close(browser);
      return { blocked: true, reason: challenge, screenshot, title: pageState.title, finalUrl: pageState.url };
    }
    const plan = planProfile(pageState.controls, fields);
    const applied = await fillPlan(page, plan, fields.resumePath);
    const after = await describePage(page);
    const missing = await missingRequired(page, after.controls);
    const name = crypto.randomUUID();
    const screenshot = await shot(page, name);
    const draft = {
      id: name,
      site: site.id,
      url,
      ref: typeof input.ref === "string" ? input.ref : "",
      fields,
      screenshot,
      title: after.title,
      finalUrl: after.url,
      missing,
      filled: applied.filled,
      failed: applied.failed,
      manual: plan.manual,
      sensitive: plan.sensitive,
      createdAt: Date.now(),
      expiresAt: Date.now() + DRAFT_TTL_MS,
      status: "prepared",
      browser,
      page,
    };
    trimDrafts();
    drafts.set(draft.id, draft);
    armExpiry(draft);
    audit("prepare", { site: site.id, ref: draft.ref, fields: applied.filled.length, missing: missing.length });
    return {
      draft: {
        id: draft.id,
        site: site.id,
        siteLabel: site.label,
        url,
        ref: draft.ref,
        title: draft.title,
        finalUrl: draft.finalUrl,
        screenshot,
        filled: applied.filled,
        failed: applied.failed,
        manual: plan.manual,
        sensitive: plan.sensitive,
        missing,
        submitSupported: site.submitSupported,
        createdAt: new Date(draft.createdAt).toISOString(),
        expiresAt: new Date(draft.expiresAt).toISOString(),
        status: draft.status,
      },
    };
  } catch (error) {
    await close(browser);
    throw error;
  }
}

async function submit(input) {
  const draft = drafts.get(input.draftId);
  if (!draft) throw new Error("that prepared application is no longer available");
  if (draft.expiresAt < Date.now()) {
    await closeDraft(draft);
    throw new Error("that prepared application expired; prepare it again");
  }
  if (draft.ref !== input.ref) throw new Error("this draft belongs to a different application");
  const site = siteById(draft.site);
  if (!site || !site.submitSupported) throw new Error(`${site?.label ?? "that site"} submission is not supported yet`);
  const page = draft.page;
  if (!page || page.isClosed() || !draft.browser) {
    await closeDraft(draft);
    throw new Error("the browser window for this draft was closed; prepare it again");
  }
  if (!requireSiteUrl(site.id, page.url())) {
    throw new Error("the open page is outside the connected site; prepare it again");
  }
  const pageState = await describePage(page);
  const challenge = detectChallenge(pageState);
  if (challenge) {
    const screenshot = await shot(page, crypto.randomUUID());
    audit("submit-blocked", { site: site.id, ref: draft.ref, reason: "challenge" });
    return { ok: false, confirmed: false, reason: challenge, screenshot };
  }
  const missing = await missingRequired(page, pageState.controls);
  if (missing.length > 0) {
    const screenshot = await shot(page, crypto.randomUUID());
    audit("submit-blocked", { site: site.id, ref: draft.ref, reason: "required-fields" });
    return {
      ok: false,
      confirmed: false,
      reason: `required fields are still empty: ${missing.map((m) => m.label).join(", ")}`,
      screenshot,
      missing,
    };
  }
  const button = await findSubmit(page);
  if (!button) {
    const screenshot = await shot(page, crypto.randomUUID());
    audit("submit-blocked", { site: site.id, ref: draft.ref, reason: "no-submit" });
    return { ok: false, confirmed: false, reason: "no submit button was found; finish this one by hand", screenshot };
  }
  const before = await shot(page, crypto.randomUUID());
  await button.locator.scrollIntoViewIfNeeded();
  await button.locator.click({ timeout: 10000 });
  await page.waitForTimeout(4500);
  const finalState = await describePage(page).catch(() => ({ url: page.url(), title: "", body: "" }));
  const signal = confirmText(finalState);
  const after = await shot(page, crypto.randomUUID()).catch(() => null);
  draft.status = signal ? "submitted" : "unconfirmed";
  audit("submit", { site: site.id, ref: draft.ref, confirmed: Boolean(signal) });
  const result = {
    ok: Boolean(signal),
    confirmed: Boolean(signal),
    reason: signal ? null : "the click went through, but the page did not confirm the application",
    finalUrl: finalState.url,
    title: finalState.title,
    screenshot: after,
    beforeScreenshot: before,
    button: button.text,
  };
  await closeDraft(draft);
  return result;
}

async function startLogin(input) {
  const site = siteById(input.site);
  if (!site) throw new Error("unknown site");
  const url = requireSiteUrl(site.id, input.url);
  const existing = logins.get(site.id);
  if (existing) await stopLogin(site.id);
  const browser = await launch(site, undefined);
  const page = browser.context.pages()[0] || (await browser.context.newPage());
  await navigate(page, url);
  const timer = setTimeout(() => {
    stopLogin(site.id).catch(() => {});
  }, 15 * 60 * 1000);
  timer.unref?.();
  logins.set(site.id, { ...browser, timer, origin: safeOrigin(page.url()) });
  audit("login-open", { site: site.id });
  return { site: site.id, url: page.url(), origin: safeOrigin(page.url()) };
}

async function completeLogin(input) {
  const site = siteById(input.site);
  if (!site) throw new Error("unknown site");
  const login = logins.get(site.id);
  if (!login) throw new Error("no login window is open for that site");
  try {
    const state = await login.context.storageState();
    const meta = vault.save(site.id, state, login.origin);
    audit("login-saved", { site: site.id });
    return meta;
  } finally {
    clearTimeout(login.timer);
    logins.delete(site.id);
    await close(login);
  }
}

async function stopLogin(siteId) {
  const login = logins.get(siteId);
  if (!login) return;
  clearTimeout(login.timer);
  logins.delete(siteId);
  await close(login);
}

function privateSessionKey(siteId) {
  return `private-${siteId}`;
}

function privateSessionFor(siteId) {
  try {
    return vault.load(privateSessionKey(siteId));
  } catch {
    return undefined;
  }
}

function privateRunView(run) {
  let finalUrl = run.url;
  try {
    finalUrl = run.page?.url?.() ?? run.url;
  } catch {
    /* a closed page keeps the last URL */
  }
  return {
    id: run.id,
    site: run.site,
    siteLabel: privateSiteById(run.site)?.label ?? run.site,
    url: run.url,
    finalUrl,
    title: run.title,
    screenshot: run.screenshot ? run.screenshot.split("/").pop() : null,
    status: run.status,
    agentAccess: run.agentAccess,
    pendingAction: pendingActionView(run.pending),
    createdAt: new Date(run.createdAt).toISOString(),
    expiresAt: new Date(run.expiresAt).toISOString(),
  };
}

async function closePrivateRun(run) {
  if (!run) return;
  if (run.timer) clearTimeout(run.timer);
  privateRuns.delete(run.id);
  if (run.browser) await close(run.browser);
  run.browser = null;
  run.page = null;
}

function armPrivateExpiry(run) {
  run.timer = setTimeout(() => {
    closePrivateRun(run).catch(() => {});
  }, Math.max(1000, run.expiresAt - Date.now()));
  run.timer.unref?.();
}

function trimPrivateRuns() {
  const open = [...privateRuns.values()].filter((run) => run.browser);
  while (open.length >= 2) {
    const oldest = open.shift();
    closePrivateRun(oldest).catch(() => {});
  }
}

function privateRunById(id) {
  const run = privateRuns.get(id);
  if (!run) throw new Error("that private browser run is no longer available");
  if (run.expiresAt < Date.now()) {
    closePrivateRun(run).catch(() => {});
    throw new Error("that private browser run expired; open it again");
  }
  return run;
}

function privateSitesStatus() {
  return PRIVATE_SITES.map((site) => {
    const key = privateSessionKey(site.id);
    let meta = null;
    try {
      meta = vault.meta(key);
    } catch {
      meta = null;
    }
    let connected = false;
    try {
      connected = Boolean(meta && fs.existsSync(vault.sessionPath(key)));
    } catch {
      connected = false;
    }
    return {
      id: site.id,
      label: site.label,
      startUrl: site.startUrl,
      connected,
      origin: meta?.origin ?? null,
      savedAt: meta?.savedAt ?? null,
      loginOpen: privateLogins.has(site.id),
    };
  });
}

function privateAuditTail(limit = 20) {
  try {
    const stat = fs.statSync(AUDIT_FILE);
    const start = Math.max(0, stat.size - 128 * 1024);
    const fd = fs.openSync(AUDIT_FILE, "r");
    const buffer = Buffer.alloc(stat.size - start);
    fs.readSync(fd, buffer, 0, buffer.length, start);
    fs.closeSync(fd);
    return buffer
      .toString("utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => {
        try {
          return JSON.parse(line);
        } catch {
          return null;
        }
      })
      .filter((entry) => entry && String(entry.event).startsWith("private-"))
      .slice(-limit)
      .reverse();
  } catch {
    return [];
  }
}

function privateStatus() {
  try {
    vault.loadKey();
  } catch {
    /* status still reports the fallback */
  }
  return {
    running: true,
    keySource: vault.status().keySource,
    headless: HEADLESS,
    sites: privateSitesStatus(),
    runs: [...privateRuns.values()].map(privateRunView),
    audit: privateAuditTail(20),
  };
}

async function startPrivateLogin(input) {
  const site = privateSiteById(input.site);
  if (!site) throw new Error("unknown private-browser site");
  const url = requirePrivateUrl(site.id, input.url || site.startUrl);
  const existing = privateLogins.get(site.id);
  if (existing) await stopPrivateLogin(site.id);
  const browser = await launch(site, undefined);
  const page = browser.context.pages()[0] || (await browser.context.newPage());
  await navigate(page, url);
  const timer = setTimeout(() => {
    stopPrivateLogin(site.id).catch(() => {});
  }, 15 * 60 * 1000);
  timer.unref?.();
  privateLogins.set(site.id, { ...browser, timer, origin: safeOrigin(page.url()) });
  audit("private-login-open", { site: site.id });
  return { site: site.id, url: page.url(), origin: safeOrigin(page.url()) };
}

async function completePrivateLogin(input) {
  const site = privateSiteById(input.site);
  if (!site) throw new Error("unknown private-browser site");
  const login = privateLogins.get(site.id);
  if (!login) throw new Error("no private sign-in window is open for that site");
  try {
    const state = await login.context.storageState();
    const meta = vault.save(privateSessionKey(site.id), state, login.origin);
    audit("private-login-saved", { site: site.id });
    return { site: site.id, origin: meta.origin, savedAt: meta.savedAt };
  } finally {
    clearTimeout(login.timer);
    privateLogins.delete(site.id);
    await close(login);
  }
}

async function stopPrivateLogin(siteId) {
  const login = privateLogins.get(siteId);
  if (!login) return;
  clearTimeout(login.timer);
  privateLogins.delete(siteId);
  await close(login);
}

async function disconnectPrivate(input) {
  const site = privateSiteById(input.site);
  if (!site) throw new Error("unknown private-browser site");
  await stopPrivateLogin(site.id);
  vault.remove(privateSessionKey(site.id));
  audit("private-disconnect", { site: site.id });
  return { disconnected: true };
}

async function openPrivateRun(input) {
  const site = privateSiteById(input.site);
  if (!site) throw new Error("unknown private-browser site");
  const url = requirePrivateUrl(site.id, input.url || site.startUrl);
  const state = privateSessionFor(site.id);
  if (!state) throw new Error(`connect ${site.label} before opening an agent-accessible run`);
  const browser = await launch(site, state);
  try {
    const page = browser.context.pages()[0] || (await browser.context.newPage());
    await navigate(page, url);
    if (!privateSiteAllows(site, page.url())) {
      throw new Error("the page redirected outside the connected site");
    }
    const pageState = await describePage(page);
    const screenshot = await shot(page, crypto.randomUUID());
    const run = {
      id: crypto.randomUUID(),
      site: site.id,
      url,
      title: pageState.title,
      screenshot,
      status: "open",
      agentAccess: input.agentAccess === true,
      pending: null,
      createdAt: Date.now(),
      expiresAt: Date.now() + PRIVATE_RUN_TTL_MS,
      browser,
      page,
    };
    trimPrivateRuns();
    privateRuns.set(run.id, run);
    armPrivateExpiry(run);
    audit("private-open", {
      site: site.id,
      run: run.id,
      agentAccess: run.agentAccess,
    });
    return { run: privateRunView(run) };
  } catch (error) {
    await close(browser);
    throw error;
  }
}

async function refreshPrivateRun(run) {
  const state = await describePage(run.page);
  run.title = state.title;
  run.url = run.page.url();
  const screenshot = await shot(run.page, crypto.randomUUID());
  if (screenshot) run.screenshot = screenshot;
  return state;
}

async function privateSnapshot(run) {
  const state = await refreshPrivateRun(run);
  return {
    run: privateRunView(run),
    page: {
      title: state.title,
      url: state.url,
      body: state.body.slice(0, 12000),
      controls: state.controls
        .filter((control) => control.visible)
        .slice(0, 40)
        .map((control) => ({
          index: control.index,
          tag: control.tag,
          type: control.type,
          label: control.label,
          aria: control.aria,
          placeholder: control.placeholder,
          name: control.name,
          id: control.id,
          required: control.required,
          disabled: control.disabled,
        })),
    },
  };
}

async function privateLocator(page, action) {
  let locator = null;
  if (action.selector) {
    locator = page.locator(action.selector).first();
  } else if (action.text) {
    locator = page.getByText(action.text, { exact: false }).first();
  }
  if (!locator) throw new Error(`${action.action} needs a selector or text`);
  if ((await locator.count()) === 0) throw new Error("the target was not found on the page");
  return locator;
}

async function assertPrivateTypeTarget(locator) {
  const info = await locator.evaluate((element) => ({
    tag: element.tagName,
    type: (element.getAttribute("type") || "").toLowerCase(),
    name: element.getAttribute("name") || "",
    id: element.getAttribute("id") || "",
    aria: element.getAttribute("aria-label") || "",
    placeholder: element.getAttribute("placeholder") || "",
    labels:
      element.labels && element.labels.length
        ? Array.from(element.labels)
            .map((label) => label.innerText)
            .join(" ")
        : "",
  }));
  const text = [info.name, info.id, info.aria, info.placeholder, info.labels].join(" ");
  if (
    ["password", "file", "hidden"].includes(info.type) ||
    isSensitiveTarget(text)
  ) {
    throw new Error("refusing to type into a credential or sensitive field");
  }
}

async function executePrivateAction(run, action) {
  const page = run.page;
  if (!page || page.isClosed() || !run.browser) {
    await closePrivateRun(run);
    throw new Error("the private browser window was closed; open it again");
  }
  const site = privateSiteById(run.site);
  if (!site) throw new Error("unknown private-browser site");
  let locator = null;
  if (action.action === "navigate") {
    await navigate(page, requirePrivateUrl(run.site, action.url));
  } else if (action.action === "click") {
    locator = await privateLocator(page, action);
    await locator.scrollIntoViewIfNeeded();
    await locator.click({ timeout: 10000 });
    await page.waitForTimeout(1500);
  } else if (action.action === "type") {
    locator = await privateLocator(page, action);
    await assertPrivateTypeTarget(locator);
    await locator.fill(action.value, { timeout: 10000 });
  } else if (action.action === "press") {
    if (action.selector || action.text) {
      locator = await privateLocator(page, action);
      await locator.press(action.key, { timeout: 10000 });
    } else {
      await page.keyboard.press(action.key);
    }
    await page.waitForTimeout(500);
  } else if (action.action === "scroll") {
    await page.mouse.wheel(0, action.amount ?? 700);
    await page.waitForTimeout(500);
  } else {
    throw new Error("unsupported private-browser action");
  }
  if (!privateSiteAllows(site, page.url())) {
    throw new Error("the page left the connected site");
  }
  const state = await describePage(page);
  run.title = state.title;
  run.url = page.url();
  const screenshot = await shot(page, crypto.randomUUID());
  if (screenshot) run.screenshot = screenshot;
  return {
    run: privateRunView(run),
    page: {
      title: state.title,
      url: state.url,
      body: state.body.slice(0, 4000),
    },
  };
}

async function proposePrivateAction(runId, input) {
  const run = privateRunById(runId);
  const action = normalizePrivateAction(input);
  if (!run.agentAccess) {
    throw new Error("agent access is off for this run; turn it on in the private browser page");
  }
  if (action.action === "read") {
    const snapshot = await privateSnapshot(run);
    audit("private-read", { site: run.site, run: run.id });
    return { ok: true, snapshot };
  }
  if (run.pending) throw new Error("an action is already waiting for approval");
  const pending = {
    id: crypto.randomUUID(),
    ...action,
    createdAt: Date.now(),
  };
  run.pending = pending;
  audit("private-action-proposed", {
    site: run.site,
    run: run.id,
    action: action.action,
    reason: action.reason,
  });
  return { pending: pendingActionView(pending), run: privateRunView(run) };
}

async function approvePrivateAction(runId, actionId, approve) {
  const run = privateRunById(runId);
  if (!run.pending || run.pending.id !== actionId) {
    throw new Error("that action is no longer waiting for approval");
  }
  const action = run.pending;
  run.pending = null;
  if (!approve) {
    audit("private-action-rejected", {
      site: run.site,
      run: run.id,
      action: action.action,
    });
    return { approved: false, run: privateRunView(run) };
  }
  try {
    const result = await executePrivateAction(run, action);
    audit("private-action-approved", {
      site: run.site,
      run: run.id,
      action: action.action,
    });
    return { approved: true, ...result };
  } catch (error) {
    audit("private-action-failed", {
      site: run.site,
      run: run.id,
      action: action.action,
    });
    throw error;
  }
}

function setPrivateAgentAccess(runId, enabled) {
  const run = privateRunById(runId);
  run.agentAccess = enabled === true;
  if (!run.agentAccess) run.pending = null;
  audit("private-agent-access", { site: run.site, run: run.id, enabled: run.agentAccess });
  return { run: privateRunView(run) };
}

async function closePrivateRunById(runId) {
  const run = privateRunById(runId);
  await closePrivateRun(run);
  audit("private-close", { run: runId });
  return { closed: true };
}

function status() {
  try {
    vault.loadKey();
  } catch {
    /* status still reports the fallback */
  }
  const vaultStatus = vault.status();
  const siteRows = SITES.map((site) => {
    const meta = vaultStatus.connected.find((item) => item.site === site.id) || null;
    return {
      id: site.id,
      label: site.label,
      submitSupported: site.submitSupported,
      connected: Boolean(meta),
      origin: meta?.origin ?? null,
      savedAt: meta?.savedAt ?? null,
      loginOpen: logins.has(site.id),
    };
  });
  return {
    running: true,
    keySource: vaultStatus.keySource,
    headless: HEADLESS,
    sites: siteRows,
    drafts: [...drafts.values()].map((draft) => ({
      id: draft.id,
      site: draft.site,
      ref: draft.ref,
      title: draft.title,
      url: draft.url,
      screenshot: draft.screenshot,
      status: draft.status,
      createdAt: new Date(draft.createdAt).toISOString(),
      expiresAt: new Date(draft.expiresAt).toISOString(),
      missing: draft.missing ?? [],
      filled: draft.filled ?? [],
      failed: draft.failed ?? [],
      manual: draft.manual ?? [],
      sensitive: draft.sensitive ?? [],
      submitSupported: siteById(draft.site)?.submitSupported ?? false,
    })),
  };
}

async function route(req, res) {
  const requestUrl = new URL(req.url, "http://worker");
  const pathname = requestUrl.pathname;
  if (pathname === "/health") return json(res, 200, { ok: true });
  if (!tokenOk(req)) return fail(res, 401, "worker token required");

  if (req.method === "GET" && pathname === "/status") return json(res, 200, status());
  if (req.method === "GET" && pathname === "/sites") return json(res, 200, { sites: publicSites() });
  if (req.method === "GET" && pathname === "/private/status") {
    return json(res, 200, privateStatus());
  }
  if (req.method === "GET" && pathname === "/private/sites") {
    return json(res, 200, { sites: publicPrivateSites() });
  }
  if (req.method === "GET" && pathname === "/private/audit") {
    const limit = Number(requestUrl.searchParams.get("limit") || 20);
    const bounded = Number.isFinite(limit) ? Math.min(50, Math.max(1, Math.trunc(limit))) : 20;
    return json(res, 200, { entries: privateAuditTail(bounded) });
  }
  if (req.method === "POST" && pathname === "/private/login/start") {
    return json(res, 200, await startPrivateLogin(await bodyOf(req)));
  }
  if (req.method === "POST" && pathname === "/private/login/complete") {
    return json(res, 200, await completePrivateLogin(await bodyOf(req)));
  }
  if (req.method === "POST" && pathname === "/private/disconnect") {
    return json(res, 200, await disconnectPrivate(await bodyOf(req)));
  }
  if (req.method === "POST" && pathname === "/private/runs") {
    return json(res, 200, await openPrivateRun(await bodyOf(req)));
  }
  const actionApproval = pathname.match(
    /^\/private\/runs\/([a-f0-9-]+)\/actions\/([a-f0-9-]+)\/approve$/,
  );
  if (req.method === "POST" && actionApproval) {
    const input = await bodyOf(req);
    return json(
      res,
      200,
      await approvePrivateAction(actionApproval[1], actionApproval[2], input.approve === true),
    );
  }
  const privateRun = pathname.match(/^\/private\/runs\/([a-f0-9-]+)(\/.*)?$/);
  if (privateRun) {
    const id = privateRun[1];
    const suffix = privateRun[2] || "";
    if (req.method === "GET" && suffix === "") {
      const run = privateRunById(id);
      await refreshPrivateRun(run);
      return json(res, 200, { run: privateRunView(run) });
    }
    if (req.method === "POST" && suffix === "/act") {
      return json(res, 200, await proposePrivateAction(id, await bodyOf(req)));
    }
    if (req.method === "POST" && suffix === "/agent-access") {
      const input = await bodyOf(req);
      return json(res, 200, setPrivateAgentAccess(id, input.enabled === true));
    }
    if (req.method === "POST" && suffix === "/close") {
      return json(res, 200, await closePrivateRunById(id));
    }
  }
  if (req.method === "POST" && pathname === "/login/start") return json(res, 200, await startLogin(await bodyOf(req)));
  if (req.method === "POST" && pathname === "/login/complete") return json(res, 200, await completeLogin(await bodyOf(req)));
  if (req.method === "POST" && pathname === "/disconnect") {
    const input = await bodyOf(req);
    const site = siteById(input.site);
    if (!site) return fail(res, 400, "unknown site");
    await stopLogin(site.id);
    vault.remove(site.id);
    audit("disconnect", { site: site.id });
    return json(res, 200, { disconnected: true });
  }
  if (req.method === "POST" && pathname === "/prepare") return json(res, 200, await prepare(await bodyOf(req)));
  if (req.method === "DELETE" && /^\/drafts\/[a-f0-9-]+$/.test(pathname)) {
    const id = pathname.slice("/drafts/".length);
    const draft = drafts.get(id);
    if (!draft) return fail(res, 404, "that prepared application is no longer available");
    await closeDraft(draft);
    audit("discard", { site: draft.site, ref: draft.ref });
    return json(res, 200, { discarded: true });
  }
  if (req.method === "POST" && pathname === "/submit") {
    const input = await bodyOf(req);
    return json(res, 200, await submit(input));
  }
  if (req.method === "GET" && pathname.startsWith("/screenshots/")) {
    const name = pathname.slice("/screenshots/".length);
    if (!/^[a-f0-9-]+\.jpg$/.test(name)) return fail(res, 400, "invalid screenshot");
    const file = path.join(SHOT_DIR, name);
    let data;
    try {
      data = fs.readFileSync(file);
    } catch {
      return fail(res, 404, "screenshot not found");
    }
    res.writeHead(200, {
      "content-type": "image/jpeg",
      "cache-control": "no-store",
      "content-length": data.length,
    });
    return res.end(data);
  }
  if (req.method === "POST" && pathname === "/shutdown") {
    json(res, 200, { stopping: true });
    setTimeout(() => shutdown(), 50);
    return;
  }
  return fail(res, 404, "not found");
}

const server = http.createServer((req, res) => {
  route(req, res).catch((error) => {
    const message = String(error?.message || error).slice(0, 300);
    audit("error", { reason: message });
    fail(res, 400, message);
  });
});

server.requestTimeout = 30_000;
server.headersTimeout = 15_000;
server.listen(0, "127.0.0.1", () => {
  const { port } = server.address();
  process.stdout.write(`CAREER_OS_BROWSER_READY ${JSON.stringify({ port })}\n`);
});

let stopping = false;
async function shutdown() {
  if (stopping) return;
  stopping = true;
  for (const site of [...logins.keys()]) await stopLogin(site);
  for (const site of [...privateLogins.keys()]) await stopPrivateLogin(site);
  for (const draft of [...drafts.values()]) await closeDraft(draft);
  for (const run of [...privateRuns.values()]) await closePrivateRun(run);
  for (const item of [...running]) await close(item);
  server.close(() => process.exit(0));
  setTimeout(() => process.exit(0), 1500).unref();
}

process.on("SIGTERM", shutdown);
process.on("SIGINT", shutdown);
