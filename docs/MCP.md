# MCP: let Claude / ChatGPT read your Place Me data

Two transports, one set of read-only tools, one privacy rule. A connected
model can read your skills, roadmap, evidence, resume sections, applications
and opportunities — to help draft a resume, suggest a roadmap, or analyse a
job description against your skills. It **cannot write anything**: there is no
write tool on either transport.

## Privacy promise

Only allowlisted fields leave this machine. **Never exposed:** your name,
college, email, phone, photo, marks/grades, profile links (LinkedIn/GitHub
profile URLs), free-text notes, API keys, uploaded files, or settings.

Every text field that does leave additionally passes the same scrub the
in-app copilot uses (`redact_personal`), so personal details typed into a
project description or company field still cannot leak. Skills, goals, target
roles and counts stay available — that is the useful part.

## The 12 tools

| Tool | Returns |
|---|---|
| `search_opportunities` | Tracked opportunities by title/organiser/skill |
| `get_opportunity` | One opportunity: deadline, eligibility, skills |
| `list_applications` | Company, role, status, applied date, next step (no notes) |
| `list_roadmap` | Milestones with status, week label, evidence link |
| `evidence_ledger` | Proof items + per-skill coverage (demonstrated vs unsupported) |
| `check_eligibility` | Posting text vs supplied facts; missing facts stay unknown |
| `get_profile_summary` | Target roles/locations, remote, timezone, graduation year, goals |
| `list_skills` | Skill name, category, status, level (no notes) |
| `get_resume_data` | Resume-included sections: education, experience, projects, achievements, hackathons, certificates + about |
| `list_hackathons` | Name, role, project, tech stack, outcome, highlights |
| `analyze_skill_gap` | Paste a job description → demonstrated / claimed / missing per skill, coverage %, next actions |
| `get_insights` | Computed counts: skills by status, roadmap progress, pipeline, evidence totals |

## Option 1 — local (Claude Desktop / Claude Code on this PC): stdio

No token, no exposure. The client launches the binary:

```json
{
  "mcpServers": {
    "place-me": {
      "command": "/home/you/.local/bin/place-me",
      "args": ["mcp"]
    }
  }
}
```

Add `"--db", "/path/to/place-me.db"` before `mcp` if your database is not in
the default data directory.

## Option 2 — web connectors (ChatGPT / Claude.ai): HTTP

Web connectors cannot launch a local process and are not on your tailnet, so
they connect to `POST /mcp` on the existing API server, guarded by its own
bearer token.

1. **Set a token** in `.env` (separate from `API_KEY`, so either can be revoked
   alone) and restart Place Me:

   ```bash
   openssl rand -hex 32   # copy the output
   # PLACE_ME_MCP_TOKEN=<that value>
   ```

   Unset or empty → `/mcp` answers `503 mcp_disabled`. Wrong token → `401`.
   Nothing about `/mcp` is reachable without it.

2. **Publish only `/mcp`** at a public HTTPS URL. Use a tunnel that targets
   the backend port, e.g. Cloudflare Tunnel or ngrok forwarding
   `https://your-name.example.com/mcp` → `http://127.0.0.1:<backend-port>/mcp`.

   **Never** use `tailscale funnel` for this: it would publish the whole app,
   login page included. Tailscale Serve is fine for your own phone/devices
   (they are on your tailnet) but ChatGPT/Claude web servers are not, so web
   connectors need the public tunnel URL.

3. **Add the connector** in ChatGPT (Settings → Connectors → Create) or
   Claude.ai (Settings → Connectors), with:
   - URL: `https://your-name.example.com/mcp`
   - Authentication: Bearer token = your `PLACE_ME_MCP_TOKEN`

4. **Revoke** any time: change `PLACE_ME_MCP_TOKEN` in `.env` and restart.
   The old token stops working immediately; nothing else is affected.

Notes on the HTTP transport: `POST` carries one JSON-RPC message; notifications
get `202` with no body; `GET` gets `405` (no SSE stream is offered — that is
final, not a bug); `DELETE` gets `200` (stateless, nothing to delete).

## Settings → MCP (the in-app surface)

Open **Settings → MCP** to see whether the endpoint is on, the exact
endpoint URL for cloud connectors, and copyable configs (stdio and HTTP).
It never shows the token value — snippets use
`Bearer <your PLACE_ME_MCP_TOKEN>`. When no public HTTPS origin is
configured it says so plainly instead of offering a loopback URL a cloud
service cannot use; publish one under **Settings → Phone access** first.
