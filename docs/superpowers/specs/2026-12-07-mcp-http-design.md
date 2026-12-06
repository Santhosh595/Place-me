# MCP HTTP endpoint — design

**Date:** 2026-12-07 · **Status:** approved by owner (option B, staged)

## Intent

Let an external AI (Claude Desktop/Code locally, ChatGPT or Claude web via a
public HTTPS URL) read this install's career data — skills, roadmap, evidence,
resume sections, applications, opportunities — to help make resumes, suggest
roadmaps, and analyse job descriptions. Personal identifiers must never be
exposed.

## Context found in repo

- A read-only MCP server already exists: `place-me mcp` over stdio
  (`crates/cli/src/mcp.rs`), 7 tools. `get_profile` there returns the full
  `Profile` including name and college (`crates/core/src/models.rs:20`) — a leak
  against this feature's requirement.
- Phone access: Tailscale Serve publishes only the Next.js frontend; `/api/*`
  is rewritten to the loopback Rust API (`next.config.ts:71`). Web MCP
  connectors are not on the tailnet and cannot use app-lock sessions, so they
  need a dedicated public path + token. `tailscale funnel` is explicitly
  forbidden by `docs/REMOTE_ACCESS.md` for the whole app.
- Privacy scrubbing already exists: `redact_personal`
  (`crates/core/src/agent/privacy.rs:35`), gated elsewhere by the
  `share_personal_details` setting.
- Gap analysis already exists: `core::gap::analyze` + `next_actions`, wired in
  `crates/api/src/routes_gap.rs` (claims built from skills + resource tags).
- Auth middleware: bearer `API_KEY` or app-lock session
  (`crates/api/src/middleware.rs`). MCP needs its own revocable token so
  revoking an AI connector does not kill other API access.

## Goals

- 12 read-only MCP tools, one dispatch shared by stdio and HTTP transports.
- Privacy by allowlist: only approved fields leave; text fields additionally
  pass `redact_personal`. No name, college, email, phone, photo, marks,
  profile links, free-text notes, API keys, uploads, or settings.
- `POST /mcp` (and `GET`/`DELETE` for streamable-HTTP session handling) on the
  existing Axum API, guarded by `PLACE_ME_MCP_TOKEN`. Unconfigured → 503.
- Keep stdio working (local Claude Desktop/Code) with the same privacy fix.

## Non-goals

- No write tools, no new server process, no frontend UI, no tunnel bundling.
- No change to phone/PWA behaviour; no `tailscale funnel`.

## Approaches considered

- **A. stdio only** — smallest, but ChatGPT/Claude web cannot spawn local
  processes. Rejected as the whole answer; kept as transport 1.
- **B. Shared dispatch + HTTP endpoint (chosen).** Stdio fix first, then HTTP
  on the existing API sharing the dispatch. Nothing wasted if only local use.
- **C. Separate MCP server process** — second server, second DB reader.
  Rejected (one-app rule).

## Tool list (12)

Existing, privacy-trimmed: `search_opportunities`, `get_opportunity`,
`list_applications` (company/role/status/nextStep only), `list_roadmap`,
`evidence_ledger`, `check_eligibility`.
Replaced: `get_profile` → `get_profile_summary` (target roles/locations,
remote, timezone, graduation year, goals; no name/college).
New: `list_skills`, `get_resume_data`, `list_hackathons`, `analyze_skill_gap`,
`get_insights` (counts by skill status, roadmap done/total, application
pipeline counts, evidence totals — computed, never hardcoded).

## Constraints

- Do not touch files with another agent's uncommitted work (frontend,
  `routes_updates.rs`, `update.sh`). In `router.rs` add a separate route block.
- Follow repo rules: tests with real output, small commits, no fake data,
  constant-time token compare, loopback binding unchanged.
- Exposure is owner's choice (Cloudflare Tunnel/ngrok to `/mcp`, or tailnet
  hostname for own devices). Docs must say so plainly.

## Success looks like

`cargo xtask verify`-style checks pass for touched crates; privacy tests prove
seeded name/college/email/phone never appear in any tool output; HTTP tests
prove 401 without token, 503 without configured token, 200 with it.
