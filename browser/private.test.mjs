import assert from "node:assert/strict";
import test from "node:test";
import {
  isSensitiveTarget,
  normalizePrivateAction,
  privateSiteAllows,
  privateSiteById,
  requirePrivateUrl,
} from "./private.mjs";

test("private sites only accept their own https hosts", () => {
  const linkedin = privateSiteById("linkedin");
  const x = privateSiteById("x");
  assert.ok(linkedin);
  assert.ok(x);
  assert.equal(privateSiteAllows(linkedin, "https://www.linkedin.com/feed/"), true);
  assert.equal(privateSiteAllows(linkedin, "https://linkedin.com/in/ada"), true);
  assert.equal(privateSiteAllows(linkedin, "https://www.linkedin.com.evil.example/"), false);
  assert.equal(privateSiteAllows(linkedin, "http://www.linkedin.com/"), false);
  assert.equal(privateSiteAllows(linkedin, "https://user:pass@linkedin.com/"), false);
  assert.equal(privateSiteAllows(x, "https://x.com/home"), true);
  assert.equal(privateSiteAllows(x, "https://twitter.com/home"), true);
  assert.equal(privateSiteAllows(x, "https://x.com.evil.example/home"), false);
  assert.throws(() => requirePrivateUrl("linkedin", "https://evil.example/"), /did not allow/);
});

test("private actions are narrow and mutating actions need a reason", () => {
  assert.throws(() => normalizePrivateAction({ action: "delete" }), /unsupported/);
  assert.throws(
    () => normalizePrivateAction({ action: "click", selector: "button" }),
    /reason/,
  );
  assert.throws(() => normalizePrivateAction({ action: "click", reason: "open menu" }), /selector or text/);
  assert.throws(
    () => normalizePrivateAction({ action: "type", selector: "input", reason: "fill", value: 7 }),
    /value/,
  );
  assert.throws(
    () => normalizePrivateAction({ action: "scroll", reason: "look", amount: 999999 }),
    /range/,
  );
  assert.deepEqual(
    normalizePrivateAction({ action: "navigate", reason: "open feed", url: "https://x.com/home" }),
    { action: "navigate", reason: "open feed", url: "https://x.com/home" },
  );
  assert.deepEqual(normalizePrivateAction({ action: "read" }), { action: "read", reason: "" });
});

test("credential-shaped targets are refused", () => {
  assert.equal(isSensitiveTarget("Password"), true);
  assert.equal(isSensitiveTarget("one-time code"), true);
  assert.equal(isSensitiveTarget("Your email"), false);
});
