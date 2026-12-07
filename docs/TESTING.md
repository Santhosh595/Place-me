# Testing sweep — 2026-12-07

Full top-to-bottom sweep run against this checkout on 2026-12-07. Every claim
below names the command that was run and the actual output. "Not available"
means the thing genuinely could not be exercised here — never a guess dressed
up as a pass.

## Summary

| Area | Command | Result |
|---|---|---|
| Rust workspace | `cargo test --workspace` | **1505 passed, 0 failed** |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| Format | `cargo fmt --all -- --check` | clean |
| Frontend types | `npm run typecheck` | clean (`tsc --noEmit`, no errors) |
| Frontend build | `npm run build` | success (incl. no-mock gate) |
| Browser smoke | `PLACE_ME_BASE=http://127.0.0.1:3000 npm run check:smoke` | `checked 108 pages and 4 text sizes / problems: 0` |
| MCP HTTP | live curl, fresh DB, token set | 401/401/200/202/405 as designed (see below) |
| MCP stdio | `printf ... \| place-me mcp` | initialize + tools/list correct, stderr clean |
| Phone (adb) | `adb devices` | **not available** — no device attached (see below) |

## Bugs found and fixed

### BUG-001 — `place-me config` printed every secret in plaintext (fixed, `ff822ea`)

- **Evidence:** `PLACE_ME_MCP_TOKEN=<value> place-me config` printed
  `"mcpToken": "<value>"` — and the same for `apiKey`, GitHub token, Telegram,
  SMTP password, webhooks, and the Postgres URL in `features`.
- **Root cause:** `Secrets`, `NotifyConfig` (credential mirror) and
  `FeatureConfig` all derived `Serialize` with raw values.
- **Fix:** manual `Serialize` impls emit `"[set]"` / `null` only. Regression
  test `serialized_config_never_contains_secret_values` seeds 7 distinct
  secret values and asserts none appear in the serialized output. Watched it
  fail first (`secret APIKEY-VALUE-1 leaked into config output`), then pass.
- **Live check after fix:** `"mcpToken": "[set]"`.

### BUG-002 — time-bomb HTTP test (fixed, `cf1e050`)

- **Evidence:** `cargo test --workspace` → 1 failure:
  `an_undated_opportunity_appears_in_the_needs_date_queue` —
  `once dated, the row belongs in the live feed` at `crates/api/tests/http.rs:360`.
- **Root cause:** test hardcoded deadline `2026-12-01`; on 2026-12-07 the row
  is *correctly* expired and out of the live feed. App behaviour was right;
  the fixture was a time bomb.
- **Fix:** fixture deadline `2099-01-15` with a comment naming the failure.
  Test passes. Other hardcoded dates in the suite are historical fixtures
  (past timestamps asserted as past) and are not live-feed dependent.

### BUG-003 — clippy `-D warnings` gate red (fixed, `40c4244` + `d9d9610`)

- **Evidence:** `cargo clippy --workspace --all-targets -- -D warnings` →
  2 errors in `crates/api/src/routes_copilot.rs` (manual char comparison,
  collapsible if) + 1 in new `crates/cli/src/lib.rs` (`to_string` in format).
- **Fix:** char-array trim + collapsed condition (behaviour identical);
  dropped redundant `to_string`. Workspace clippy now clean; `cargo fmt`
  applied and re-verified (159 api lib tests still pass).

## MCP verification (measured, live)

Fresh database, backend on `127.0.0.1:4499`, `PLACE_ME_MCP_TOKEN` set:

| Request | Result |
|---|---|
| `POST /mcp` initialize, no token | `401 {"code":"unauthorized"}` |
| `POST /mcp` initialize, wrong token | `401` |
| `POST /mcp` initialize, correct token | `200`, `protocolVersion 2024-11-05` |
| `POST /mcp` tools/list | 12 tools |
| `POST /mcp` tools/call `list_skills` | `{"count":0,"items":[]}` |
| `POST /mcp` tools/call `get_profile_summary` | only targetRoles/targetLocations/remoteOk/timezone/graduationYear/goalsText — no name/college |
| `POST /mcp` notification | `202`, empty body |
| `GET /mcp` | `405 method_not_allowed` (no SSE stream by design) |

Privacy unit tests seed name/college/email/phone into profile, skills,
resume doc and hackathons, then assert none of those strings appear in any
tool output (`crates/db/src/mcp_tools.rs` tests). HTTP auth tests cover
503 (no token configured), 401, 200, 202, 405.

## Live stack observation (not a bug)

While sweeping, `http://127.0.0.1:3000/api/health` returned `500` and no
backend was listening on 4000/4100/4200. The running frontend proxies
`/api/*` to `127.0.0.1:4000` (build-baked rewrite), where nothing was
running. Starting an isolated backend on :4000 made `/api/health` and
`/api/opportunities` return 200 through the user's own frontend — proving
cause and effect. The user's long-running frontend process was not touched.
**If the app looks broken, check the backend is actually running.**

## Phone / mobile — not available

`adb devices` → `List of devices attached` (empty). Developer options may be
enabled on the phone, but no device is reachable over USB/adb in this
environment, so no on-device check was possible. The mobile web experience
was instead verified at 390×844 in the browser smoke test (both themes,
108 pages, 0 problems) — that covers layout/overflow/console errors, but it
is **not** a substitute for a real-device PWA/install check. To close this:
connect the phone by USB with USB debugging authorised, or reach the PC over
Tailscale Serve and open the app (see `docs/REMOTE_ACCESS.md`).

## Environment note

The disk filled to 0 MB free mid-sweep (build artifacts + temp). Freed
~5 GB by removing Rust incremental caches and running `cargo clean` in the
repo. Rebuilds take a few minutes after a clean; nothing was lost.
