#!/usr/bin/env node
/**
 * Compare the audited TypeScript wire declarations with the Rust contract.
 *
 * `contracts/core-wire.json` is checked against real serde output by
 * `crates/core/tests/wire_contract.rs`; this script checks the matching
 * declarations in `lib/api/types.ts` against the same manifest. The audit
 * covers the core entity shapes below — it does not claim every hand-written
 * API type is generated.
 */
import { readFile } from "node:fs/promises";

const manifest = JSON.parse(await readFile(new URL("../contracts/core-wire.json", import.meta.url), "utf8"));
const source = await readFile(new URL("../lib/api/types.ts", import.meta.url), "utf8");

const ALIASES = { ApplicationView: "Application" };

function declarationFields(name) {
  const target = ALIASES[name] ?? name;
  const start = source.indexOf(`export type ${target} = {`);
  if (start < 0) return null;
  const open = source.indexOf("{", start);
  let depth = 0;
  let end = -1;
  for (let i = open; i < source.length; i += 1) {
    if (source[i] === "{") depth += 1;
    if (source[i] === "}" && --depth === 0) {
      end = i;
      break;
    }
  }
  if (end < 0) return null;
  const body = source.slice(open + 1, end);
  // Top-level fields only: nested object fields (e.g. DoctorReport.log.lines)
  // belong to their own declarations, not this shape's key set.
  const fields = [];
  let inner = 0;
  for (const line of body.split("\n")) {
    const top = inner === 0 ? line.match(/^\s*([A-Za-z_$][\w$]*)\??\s*:/) : null;
    if (top) fields.push(top[1]);
    for (const ch of line) {
      if (ch === "{") inner += 1;
      else if (ch === "}") inner -= 1;
    }
  }
  return fields.sort();
}

const failures = [];
// TS OpportunityDetail = Opportunity & { ...extras }: its effective key
// set is the union, checked against the Rust OpportunityView entry.
const EFFECTIVE = { OpportunityView: ["Opportunity", "OpportunityDetail"] };

for (const [name, expected] of Object.entries(manifest)) {
  let actual = declarationFields(name);
  if (!actual && EFFECTIVE[name]) {
    const parts = EFFECTIVE[name].map((part) => declarationFields(part) ?? []);
    // OpportunityDetail's own block follows `& {`; declarationFields finds
    // the first block, so also scan the intersection tail explicitly.
    const detailStart = source.indexOf("export type OpportunityDetail =");
    if (detailStart >= 0) {
      const tail = source.slice(detailStart);
      const amp = tail.indexOf("& {");
      if (amp >= 0) {
        const open = tail.indexOf("{", amp);
        let depth = 0;
        let end = -1;
        for (let i = open; i < tail.length; i += 1) {
          if (tail[i] === "{") depth += 1;
          if (tail[i] === "}" && --depth === 0) { end = i; break; }
        }
        if (end > open) {
          const body = tail.slice(open + 1, end);
          const extra = [...body.matchAll(/^\s*([A-Za-z_$][\w$]*)\??\s*:/gm)].map((m) => m[1]);
          parts.push(extra);
        }
      }
    }
    actual = parts.length ? [...new Set(parts.flat())].sort() : null;
  }
  if (!actual) {
    failures.push(`${name}: TypeScript declaration not found`);
    continue;
  }
  const wanted = [...expected].sort();
  if (JSON.stringify(actual) !== JSON.stringify(wanted)) {
    failures.push(`${name}: expected [${wanted.join(", ")}], got [${actual.join(", ")}]`);
  }
}

if (failures.length > 0) {
  console.error(`Wire contract drift:\n${failures.map((failure) => `  - ${failure}`).join("\n")}`);
  process.exit(1);
}

console.log(`Wire contract OK: ${Object.keys(manifest).length} audited shapes`);
