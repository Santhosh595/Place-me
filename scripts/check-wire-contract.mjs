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

function declarationFields(name) {
  const start = source.indexOf(`export type ${name} = {`);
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
for (const [name, expected] of Object.entries(manifest)) {
  const actual = declarationFields(name);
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
