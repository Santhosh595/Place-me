import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { Vault } from "./vault.mjs";

test("encrypts a session at rest and removes it", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "career-os-vault-"));
  try {
    const vault = new Vault(dir);
    const state = {
      cookies: [{ name: "session", value: "not-on-disk", domain: "example.com" }],
      origins: [{ origin: "https://example.com", localStorage: [] }],
    };
    const meta = vault.save("greenhouse", state, "https://boards.greenhouse.io/acme");
    assert.equal(meta.site, "greenhouse");
    const file = path.join(dir, "browser", "sessions", "greenhouse.json");
    const raw = fs.readFileSync(file, "utf8");
    assert.equal(raw.includes("not-on-disk"), false);
    assert.equal(fs.statSync(file).mode & 0o777, 0o600);
    assert.deepEqual(vault.load("greenhouse"), state);
    assert.equal(vault.status().connected.length, 1);
    vault.remove("greenhouse");
    assert.equal(vault.status().connected.length, 0);
    assert.equal(fs.existsSync(file), false);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
