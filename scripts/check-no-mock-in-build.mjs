#!/usr/bin/env node
/**
 * Fails the production build if fixture data or a mock transport is reachable
 * from the shipped frontend. The new UI has no mock adapter, so any match is a
 * regression: it means someone reintroduced a path that can show invented rows.
 */
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const ROOT = process.cwd();
const SCAN_DIRS = ["app", "components", "lib"];
const BANNED = [
  "NEXT_PUBLIC_CAREER_OS_MOCK",
  "lib/contract/mock",
  "lib/mock/data",
  "/mock-data",
];
const EXTS = new Set([".ts", ".tsx", ".js", ".jsx", ".mjs"]);
const SKIP = new Set(["node_modules", ".next", ".next-dev", ".git", "target"]);

const offenders = [];
function walk(dir) {
  let entries;
  try {
    entries = readdirSync(dir);
  } catch {
    return;
  }
  for (const entry of entries) {
    if (SKIP.has(entry)) continue;
    const abs = join(dir, entry);
    if (statSync(abs).isDirectory()) {
      walk(abs);
      continue;
    }
    if (!EXTS.has(entry.slice(entry.lastIndexOf(".")))) continue;
    const src = readFileSync(abs, "utf8");
    for (const token of BANNED) {
      if (src.includes(token)) offenders.push(`${relative(ROOT, abs)}: ${token}`);
    }
  }
}

for (const dir of SCAN_DIRS) walk(join(ROOT, dir));

if (offenders.length > 0) {
  console.error("build refused: fixture/mock code is reachable from production frontend\n");
  for (const item of offenders) console.error(`  ${item}`);
  process.exit(1);
}
console.log("no-mock-in-build: clean");
