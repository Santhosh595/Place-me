import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { chromium } from "playwright-core";
import { chromePath } from "./chrome.mjs";
import {
  classifyControl,
  describePage,
  fillPlan,
  detectChallenge,
  findSubmit,
  isPrivateHost,
  missingRequired,
  planProfile,
} from "./form.mjs";

function launchOptions() {
  const executablePath = chromePath();
  return executablePath ? { headless: true, executablePath } : { headless: true };
}

const base = {
  index: 0,
  tag: "INPUT",
  type: "text",
  name: "",
  id: "",
  placeholder: "",
  aria: "",
  autocomplete: "",
  label: "",
  required: false,
  disabled: false,
  readOnly: false,
  visible: true,
  options: [],
};

test("classifies common application fields without touching sensitive ones", () => {
  const cases = [
    ["First Name", "firstName"],
    ["Last Name", "lastName"],
    ["Full name", "fullName"],
    ["Email address", "email"],
    ["Phone", "phone"],
    ["LinkedIn URL", "linkedin"],
    ["GitHub", "github"],
    ["Portfolio", "website"],
    ["Current company", "company"],
    ["Location (City)", "location"],
    ["Gender", "sensitive"],
    ["Do you require visa sponsorship?", "sensitive"],
    ["Resume/CV", "resume"],
    ["Personal Website / Google Scholar / Semantic Scholar Page", "manual"],
    ["Why do you want this role?", "manual"],
    ["Have you published a first-author paper? Please name the conference.", "manual"],
  ];
  for (const [label, expected] of cases) {
    assert.equal(classifyControl({ ...base, label, type: label === "Resume/CV" ? "file" : "text" }), expected, label);
  }
});

test("plans only values present in the profile and reports required gaps", () => {
  const controls = [
    { ...base, index: 0, label: "First Name", required: true },
    { ...base, index: 1, label: "Email address", type: "email", required: true },
    { ...base, index: 2, label: "Gender" },
    { ...base, index: 3, label: "Resume/CV", type: "file", required: true },
  ];
  const plan = planProfile(controls, { firstName: "Ada", email: "ada@example.com" });
  assert.deepEqual(plan.fills.map((fill) => fill.key), ["firstName", "email"]);
  assert.equal(plan.manual.length, 1);
  assert.equal(plan.sensitive.length, 1);
});

test("refuses private and loopback hosts", () => {
  assert.equal(isPrivateHost("127.0.0.1"), true);
  assert.equal(isPrivateHost("localhost"), true);
  assert.equal(isPrivateHost("10.0.0.5"), true);
  assert.equal(isPrivateHost("192.168.1.1"), true);
  assert.equal(isPrivateHost("172.20.0.1"), true);
  assert.equal(isPrivateHost("169.254.169.254"), true);
  assert.equal(isPrivateHost("[::1]"), true);
  assert.equal(isPrivateHost("::"), true);
  assert.equal(isPrivateHost("fe80::1"), true);
  assert.equal(isPrivateHost("fd00::1"), true);
  assert.equal(isPrivateHost("::ffff:127.0.0.1"), true);
  assert.equal(isPrivateHost("64:ff9b::a00:1"), true);
  assert.equal(isPrivateHost("2001:db8::1"), true);
  assert.equal(isPrivateHost("localhost."), true);
  assert.equal(isPrivateHost("boards.greenhouse.io"), false);
  assert.equal(isPrivateHost("2606:4700:4700::1111"), false);
});

test("fills a local form and finds its submit button", async () => {
  const browser = await chromium.launch(launchOptions());
  try {
    const page = await browser.newPage();
    await page.setContent(`
      <form>
        <label for="first">First Name</label><input id="first" required>
        <label for="email">Email</label><input id="email" type="email" required>
        <label for="gender">Gender</label><select id="gender"><option></option><option>Woman</option></select>
        <label for="resume">Resume</label><input id="resume" type="file" required>
        <button type="submit">Submit application</button>
      </form>
    `);
    const state = await describePage(page);
    const plan = planProfile(state.controls, { firstName: "Ada", email: "ada@example.com" });
    assert.deepEqual(plan.fills.map((fill) => fill.key), ["firstName", "email"]);
    const filled = await fillPlan(page, plan, undefined);
    assert.deepEqual(filled.failed, []);
    const after = await describePage(page);
    const missing = await missingRequired(page, after.controls);
    assert.deepEqual(missing.map((item) => item.label), ["Resume"]);
    const submit = await findSubmit(page);
    assert.equal(submit?.text, "submit application");
  } finally {
    await browser.close();
  }
});

test("file upload survives fields inserted after the plan was built", async () => {
  const browser = await chromium.launch(launchOptions());
  const resume = path.join(os.tmpdir(), `career-os-resume-${process.pid}.pdf`);
  fs.writeFileSync(resume, "%PDF-1.4\n");
  try {
    const page = await browser.newPage();
    await page.setContent(`
      <form>
        <label for="first">First Name</label><input id="first" name="first" required>
        <div id="extra"></div>
        <label for="resume">Resume</label><input id="resume" name="resume" type="file" required>
        <button type="submit">Submit application</button>
      </form>
    `);
    const state = await describePage(page);
    const plan = planProfile(state.controls, { firstName: "Ada", resumePath: resume });
    await page.evaluate(() => {
      const input = document.createElement("input");
      input.id = "lazy";
      input.name = "lazy";
      document.getElementById("extra").appendChild(input);
    });
    const filled = await fillPlan(page, plan, resume);
    assert.deepEqual(filled.failed, []);
    assert.deepEqual(filled.filled, ["First Name", "Resume"]);
    const after = await describePage(page);
    const missing = await missingRequired(page, after.controls);
    assert.deepEqual(missing, []);
  } finally {
    await browser.close();
    fs.rmSync(resume, { force: true });
  }
});

test("a reCAPTCHA error notice is not an active challenge", () => {
  assert.equal(
    detectChallenge({
      url: "https://job-boards.greenhouse.io/example/jobs/1",
      title: "Job Application",
      body: "Could not connect to the reCAPTCHA service. Please check your internet connection and retry to get a reCAPTCHA challenge.",
    }),
    null,
  );
  assert.equal(
    detectChallenge({
      url: "https://example.com/challenge",
      title: "Just a moment...",
      body: "Checking your browser before accessing.",
    }),
    "checking your browser",
  );
  assert.equal(
    detectChallenge({
      url: "https://example.com/apply",
      title: "Application",
      body: "Please complete the captcha to continue.",
    }),
    "complete the captcha",
  );
});
