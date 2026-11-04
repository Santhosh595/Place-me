import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import test from "node:test";

function startWorker(dataDir, token) {
  const child = spawn(process.execPath, [path.join(import.meta.dirname, "worker.mjs")], {
    env: {
      ...process.env,
      CAREER_OS_DATA_DIR: dataDir,
      CAREER_OS_BROWSER_TOKEN: token,
      CAREER_OS_BROWSER_HEADLESS: "1",
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  return new Promise((resolve, reject) => {
    let buffer = "";
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      reject(new Error("worker did not start"));
    }, 15000);
    child.stdout.on("data", (chunk) => {
      buffer += chunk.toString("utf8");
      const line = buffer.split("\n").find((row) => row.startsWith("CAREER_OS_BROWSER_READY "));
      if (!line) return;
      clearTimeout(timer);
      const ready = JSON.parse(line.slice("CAREER_OS_BROWSER_READY ".length));
      resolve({ child, port: ready.port });
    });
    child.on("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`worker exited with ${code}`));
    });
  });
}

test("worker handshakes, requires its token and shuts down", async () => {
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "career-os-worker-"));
  const token = "a".repeat(48);
  const { child, port } = await startWorker(dataDir, token);
  try {
    const denied = await fetch(`http://127.0.0.1:${port}/status`);
    assert.equal(denied.status, 401);
    const status = await fetch(`http://127.0.0.1:${port}/status`, {
      headers: { "x-career-os-token": token },
    });
    assert.equal(status.status, 200);
    const body = await status.json();
    assert.equal(body.running, true);
    assert.equal(body.sites.length >= 3, true);
    assert.equal(body.sites.some((site) => site.id === "greenhouse"), true);
    const privateStatus = await fetch(`http://127.0.0.1:${port}/private/status`, {
      headers: { "x-career-os-token": token },
    });
    assert.equal(privateStatus.status, 200);
    const privateBody = await privateStatus.json();
    assert.equal(privateBody.sites.some((site) => site.id === "linkedin"), true);
    assert.equal(privateBody.sites.some((site) => site.id === "x"), true);
    assert.deepEqual(privateBody.runs, []);
    const missingSession = await fetch(`http://127.0.0.1:${port}/private/runs`, {
      method: "POST",
      headers: {
        "x-career-os-token": token,
        "content-type": "application/json",
      },
      body: JSON.stringify({
        site: "linkedin",
        url: "https://www.linkedin.com/feed/",
        agentAccess: true,
      }),
    });
    assert.equal(missingSession.status, 400);
    const missingBody = await missingSession.json();
    assert.match(missingBody.error.message, /connect LinkedIn/);
    const stopped = await fetch(`http://127.0.0.1:${port}/shutdown`, {
      method: "POST",
      headers: { "x-career-os-token": token },
    });
    assert.equal(stopped.status, 200);
    await new Promise((resolve) => child.once("exit", resolve));
  } finally {
    if (!child.killed) child.kill("SIGTERM");
    fs.rmSync(dataDir, { recursive: true, force: true });
  }
});
