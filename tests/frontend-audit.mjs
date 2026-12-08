#!/usr/bin/env node
import { chromium } from "@playwright/test";

const BASE = process.env.PLACE_ME_BASE ?? "http://127.0.0.1:3000";
const ROUTES = [
  "/", "/opportunities", "/applications", "/calendar", "/notifications",
  "/resume", "/workspace", "/copilot", "/settings", "/sources", "/updates",
];
const VIEWPORTS = [
  { name: "desktop-1440", width: 1440, height: 900, isMobile: false, hasTouch: false },
  { name: "laptop-1280", width: 1280, height: 800, isMobile: false, hasTouch: false },
  { name: "tablet-768", width: 768, height: 1024, isMobile: true, hasTouch: true },
  { name: "phone-390", width: 390, height: 844, isMobile: true, hasTouch: true },
  { name: "small-phone-320", width: 320, height: 568, isMobile: true, hasTouch: true },
];

const browser = await chromium.launch({ headless: true, executablePath: process.env.CHROME_PATH || undefined });
const findings = [];
const pages = [];

for (const viewport of VIEWPORTS) {
  const context = await browser.newContext({
    viewport: { width: viewport.width, height: viewport.height },
    isMobile: viewport.isMobile,
    hasTouch: viewport.hasTouch,
    deviceScaleFactor: viewport.isMobile ? 2 : 1,
  });
  // Exercise both appearance themes on the phone widths; desktop uses dark.
  const themes = viewport.name.includes("phone") ? ["dark", "light"] : ["dark"];
  for (const theme of themes) {
    const page = await context.newPage();
    const consoleErrors = [];
    const pageErrors = [];
    const failedRequests = [];
    page.on("console", (m) => { if (m.type() === "error") consoleErrors.push(m.text().slice(0, 240)); });
    page.on("pageerror", (e) => pageErrors.push(String(e).slice(0, 240)));
    page.on("requestfailed", (r) => failedRequests.push(`${r.method()} ${r.url()} ${r.failure()?.errorText ?? ""}`.slice(0, 300)));
    page.on("response", (r) => { if (r.status() >= 400) failedRequests.push(`${r.status()} ${r.request().method()} ${r.url()}`.slice(0, 300)); });
    await page.addInitScript((value) => {
      try { localStorage.setItem("place-me:theme", value); } catch {}
      try { localStorage.setItem("place-me:color-mode", value); } catch {}
    }, theme);

    for (const route of ROUTES) {
      const started = Date.now();
      let status = 0;
      try {
        const response = await page.goto(BASE + route, { waitUntil: "domcontentloaded", timeout: 30000 });
        status = response?.status() ?? 0;
        await page.waitForTimeout(900);
      } catch (e) {
        findings.push(`${viewport.name}/${theme} ${route}: navigation error ${String(e).slice(0, 200)}`);
        continue;
      }

      const metrics = await page.evaluate(() => {
        const nav = performance.getEntriesByType("navigation")[0];
        const paints = Object.fromEntries(performance.getEntriesByType("paint").map((p) => [p.name, Math.round(p.startTime)]));
        const resources = performance.getEntriesByType("resource");
        const doc = document.documentElement;
        const body = document.body;
        const controls = [...document.querySelectorAll('button, a[href], input, select, textarea, [role="button"], [tabindex]')];
        const visible = (el) => {
          const r = el.getBoundingClientRect();
          const s = getComputedStyle(el);
          return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none";
        };
        const labelOf = (el) => (el.getAttribute("aria-label") || el.innerText || el.value || el.placeholder || el.getAttribute("title") || el.tagName).trim().replace(/\s+/g, " ").slice(0, 80);
        const vis = controls.filter(visible);
        const disabled = vis.filter((el) => el.disabled || el.getAttribute("aria-disabled") === "true").map(labelOf);
        const tiny = vis.filter((el) => {
          const r = el.getBoundingClientRect();
          return (r.width < 24 || r.height < 24) && ["BUTTON", "A", "INPUT", "SELECT", "TEXTAREA"].includes(el.tagName);
        }).slice(0, 12).map((el) => `${labelOf(el)} ${Math.round(el.getBoundingClientRect().width)}x${Math.round(el.getBoundingClientRect().height)}`);
        const noName = vis.filter((el) => ["BUTTON", "A"].includes(el.tagName) && !labelOf(el)).length;
        const clsEntries = performance.getEntriesByType("layout-shift").filter((e) => !e.hadRecentInput);
        return {
          title: document.title,
          statusText: body.innerText.slice(0, 120).replace(/\s+/g, " "),
          domContentLoaded: nav ? Math.round(nav.domContentLoadedEventEnd) : null,
          load: nav ? Math.round(nav.loadEventEnd) : null,
          responseEnd: nav ? Math.round(nav.responseEnd) : null,
          firstPaint: paints["first-paint"] ?? null,
          firstContentfulPaint: paints["first-contentful-paint"] ?? null,
          resourceCount: resources.length,
          transferBytes: resources.reduce((sum, r) => sum + (r.transferSize || 0), 0),
          decodedBytes: resources.reduce((sum, r) => sum + (r.decodedBodySize || 0), 0),
          slowest: resources.slice().sort((a, b) => b.duration - a.duration).slice(0, 5).map((r) => ({ name: r.name.split("/").slice(-2).join("/"), duration: Math.round(r.duration), transfer: r.transferSize || 0 })),
          overflowX: Math.max(0, doc.scrollWidth - doc.clientWidth, body ? body.scrollWidth - doc.clientWidth : 0),
          scrollHeight: doc.scrollHeight,
          visibleControls: vis.length,
          disabledControls: disabled.slice(0, 20),
          disabledCount: disabled.length,
          tinyControls: tiny,
          unnamedButtonsLinks: noName,
          cls: Math.round(clsEntries.reduce((sum, e) => sum + e.value, 0) * 1000) / 1000,
          headings: [...document.querySelectorAll("h1,h2,h3")].slice(0, 5).map((e) => e.innerText.trim().slice(0, 80)),
        };
      });

      const routeFindings = [];
      if (status >= 400) routeFindings.push(`HTTP ${status}`);
      if (metrics.overflowX > 1) routeFindings.push(`horizontal overflow ${metrics.overflowX}px`);
      if (metrics.unnamedButtonsLinks) routeFindings.push(`${metrics.unnamedButtonsLinks} unnamed button/link(s)`);
      if (metrics.tinyControls.length) routeFindings.push(`tiny targets: ${metrics.tinyControls.join(", ")}`);
      if (consoleErrors.length) routeFindings.push(`console: ${consoleErrors.join(" | ")}`);
      if (pageErrors.length) routeFindings.push(`pageerror: ${pageErrors.join(" | ")}`);
      if (failedRequests.length) routeFindings.push(`failed resources: ${[...new Set(failedRequests)].slice(0, 5).join(" | ")}`);
      pages.push({ viewport: viewport.name, theme, route, status, wallMs: Date.now() - started, ...metrics });
      if (routeFindings.length) findings.push(`${viewport.name}/${theme} ${route}: ${routeFindings.join("; ")}`);
    }
    await page.close();
  }
  await context.close();
}

await browser.close();
console.log(JSON.stringify({ base: BASE, pages, findings }, null, 2));
if (findings.length) process.exitCode = 2;
