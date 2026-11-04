#!/usr/bin/env node
/**
 * Browser smoke test against a running production build.
 *
 * It checks real routes in both themes and at desktop/mobile widths, then proves
 * the reader's text-size setting changes computed font size (not just the CSS
 * variable). It also drives the hackathon page against the real API when a
 * record can be created.
 *
 *   CAREER_OS_BASE=http://127.0.0.1:3000 node tests/smoke.mjs
 */
import { chromium } from "@playwright/test";
import { chromePath } from "../browser/chrome.mjs";

const BASE = process.env.CAREER_OS_BASE ?? "http://127.0.0.1:3000";
const CHROME = chromePath();

const ROUTES = [
  "/", "/opportunities", "/trust", "/offer", "/applications", "/calendar", "/apps",
  "/roadmap", "/learning", "/gap", "/resources", "/review", "/insights", "/resume",
  "/resume/edit", "/workspace", "/perks", "/targets", "/sources", "/diagnostics",
  "/copilot", "/schedules", "/integrations", "/settings", "/hackathons", "/content", "/updates",
];

const errors = [];
const results = [];
const SCALES = { small: 0.9, medium: 1, large: 1.15, xlarge: 1.3 };

function fail(message) {
  errors.push(message);
}

async function measure(page, route, theme, width) {
  const pageErrors = [];
  const consoleErrors = [];
  page.on("pageerror", (error) => pageErrors.push(String(error).slice(0, 240)));
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text().slice(0, 240));
  });

  const response = await page.goto(BASE + route, {
    waitUntil: "domcontentloaded",
    timeout: 30_000,
  });
  await page.waitForTimeout(650);
  const state = await page.evaluate(() => ({
    overflow: document.documentElement.scrollWidth - window.innerWidth,
    text: document.body.innerText,
  }));
  const markers = [
    "did not load",
    "Application error",
    "Unhandled Runtime Error",
    "404 Not Found",
    "This page could not be found",
  ]
    .filter((marker) => state.text.includes(marker));
  const row = {
    route,
    theme,
    width,
    status: response?.status() ?? 0,
    overflow: state.overflow,
    pageErrors,
    consoleErrors,
    markers,
  };
  results.push(row);

  if (row.status >= 400) fail(`${route} ${theme}/${width}: HTTP ${row.status}`);
  if (row.overflow > 1) fail(`${route} ${theme}/${width}: overflows by ${row.overflow}px`);
  if (pageErrors.length) fail(`${route} ${theme}/${width}: ${pageErrors.join(" | ")}`);
  if (consoleErrors.length) fail(`${route} ${theme}/${width}: console ${consoleErrors.join(" | ")}`);
  if (markers.length) fail(`${route} ${theme}/${width}: markers ${markers.join(", ")}`);
}

async function main() {
  const browser = await chromium.launch({ headless: true, executablePath: CHROME });
  try {
    const opportunity = await fetch(`${BASE}/api/opportunities?limit=1`)
      .then((response) => (response.ok ? response.json() : null))
      .catch(() => null);
    const detail = opportunity?.items?.[0]?.id;
    const routes = detail ? [...ROUTES, `/opportunities/${detail}`] : ROUTES;

    for (const theme of ["dark", "light"]) {
      for (const [width, height] of [[1440, 1000], [390, 844]]) {
        const context = await browser.newContext({ viewport: { width, height } });
        await context.addInitScript((value) => {
          localStorage.setItem("career-theme", value);
        }, theme);
        for (const route of routes) {
          const page = await context.newPage();
          try {
            await measure(page, route, theme, width);
          } catch (error) {
            fail(`${route} ${theme}/${width}: ${String(error).slice(0, 240)}`);
          } finally {
            await page.close();
          }
        }
        await context.close();
      }
    }

    for (const [size, expected] of Object.entries(SCALES)) {
      const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
      await context.addInitScript((value) => {
        localStorage.setItem("career-theme", "dark");
        localStorage.setItem("career-appearance", JSON.stringify({ textSize: value }));
      }, size);
      const page = await context.newPage();
      await page.goto(`${BASE}/settings`, { waitUntil: "domcontentloaded" });
      await page.waitForTimeout(500);
      const measured = await page.evaluate(() => {
        const el = document.querySelector('[class*="text-[44px]"]');
        return {
          variable: getComputedStyle(document.documentElement).getPropertyValue("--text-scale").trim(),
          data: document.documentElement.dataset.textSize,
          fontSize: el ? parseFloat(getComputedStyle(el).fontSize) : null,
        };
      });
      if (measured.variable !== String(expected)) {
        fail(`text size ${size}: --text-scale=${measured.variable}, expected ${expected}`);
      }
      if (measured.data !== size) fail(`text size ${size}: data-text-size=${measured.data}`);
      const wanted = 44 * expected;
      if (measured.fontSize === null || Math.abs(measured.fontSize - wanted) > 0.2) {
        fail(`text size ${size}: rendered ${measured.fontSize}px, expected ${wanted.toFixed(1)}px`);
      }
      await context.close();
    }

    const kinds = await fetch(`${BASE}/api/sources/kinds`)
      .then((response) => (response.ok ? response.json() : []))
      .catch(() => []);
    for (const id of ["remotive", "arbeitnow", "remoteok"]) {
      if (!kinds.some((kind) => kind.id === id)) fail(`source kinds: ${id} missing`);
    }

    const stamp = Date.now();
    const created = await fetch(`${BASE}/api/hackathons`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        name: `Smoke hackathon ${stamp}`,
        status: "planned",
        mode: "virtual",
        startDate: "2026-11-01",
        endDate: "2026-11-02",
        summary: "Created by the browser smoke test.",
      }),
    }).then((response) => (response.ok ? response.json() : null));
    if (!created?.id) {
      fail("hackathons: API create failed");
    } else {
      const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
      const page = await context.newPage();
      await page.goto(`${BASE}/hackathons`, { waitUntil: "domcontentloaded" });
      await page.waitForTimeout(800);
      const body = await page.innerText("body");
      if (!body.includes(created.name)) fail("hackathons: created record did not render");
      const add = page.getByRole("button", { name: "Add to resume" }).first();
      if ((await add.count()) === 0) {
        fail("hackathons: Add to resume button is missing");
      } else {
        await add.click();
        await page.waitForTimeout(700);
        const after = await page.innerText("body");
        if (!/added to the resume|updated in the resume/.test(after)) {
          fail("hackathons: Add to resume did not report success");
        }
        const profile = await fetch(`${BASE}/api/resume/profile`)
          .then((response) => (response.ok ? response.json() : null))
          .catch(() => null);
        const entries = profile?.profile?.sections?.hackathons;
        const saved = Array.isArray(entries)
          ? entries.find((entry) => entry.id === `hackathon-${created.id}`)
          : null;
        if (!saved) {
          fail("hackathons: resume entry was not written");
        } else if (!String(saved.title ?? "").includes(created.name)) {
          fail("hackathons: resume entry has the wrong title");
        }
      }
      await fetch(`${BASE}/api/hackathons/${created.id}`, { method: "DELETE" });
      await context.close();
    }
  } finally {
    await browser.close();
  }

  console.log(`checked ${results.length} pages and ${Object.keys(SCALES).length} text sizes`);
  console.log(`problems: ${errors.length}`);
  for (const error of errors) console.log(`  FAIL ${error}`);
  if (errors.length) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
