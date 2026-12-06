# Place Me

A local-first workspace for a student job search: opportunities, a deterministic
scam check, applications, deadlines, documents, resume, learning plan, and the
hackathons worth putting on a resume.

Two processes, one database:

- **Rust backend** (`crates/`) - Axum API, SQLite, connectors, trust rules,
  scheduling, resume rendering, agent tools.
- **Next.js frontend** (`app/`, `components/`, `lib/`) - the production UI,
  served on `:3000`, talking to the backend through one `/api/:path*` rewrite.

There is no mock mode and no fixture transport in the shipped frontend.

## Install

Linux and macOS:

```bash
curl -fsSL https://raw.githubusercontent.com/Santhosh595/place-me/main/install.sh | bash
```

Windows PowerShell:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -Command "iwr -useb https://raw.githubusercontent.com/Santhosh595/place-me/main/install.ps1 | iex"
```

The installer installs missing Node.js and Rust prerequisites, clones or updates
the app, builds both halves, creates a launcher, starts the processes, and opens
the app. Linux also installs missing Git and C build tools.

- Linux: installs `git` and C build tools with the system package manager when
  needed, and uses a portable Node.js and Rust toolchain under
  `~/.local/share/place-me/toolchain` when the system copies are missing or too
  old.
- macOS: requires Xcode Command Line Tools (`xcode-select --install`); the
  installer adds portable Node.js and Rust when the system copies are missing or
  too old.
- Windows: installs Git, Node.js LTS, Rust, and the Visual Studio C++ build
  tools with `winget`, then creates desktop and Start-menu shortcuts.

The default checkout is `~/place-me` (`%USERPROFILE%\place-me` on Windows). Set
`PLACE_ME_DIR` to use another location.

The first run is empty: no demo rows, no source enabled, no provider configured.
The Opportunities empty state has a **Set up & sync** button that creates the
public student feeds and fetches them in one action, with live per-source
progress.

### Options

Linux installer:

```bash
bash install.sh --foreground   # keep both processes in this terminal
bash install.sh --no-start     # install and build only
bash install.sh --no-open      # start without opening a window
```

Windows installer:

```powershell
.\install.ps1 -NoStart
.\install.ps1 -NoOpen
```

After installation, the wrapper is available at `~/.local/bin/place-me`:

```bash
place-me status
place-me update
place-me stop
```

On Windows, use the **Place Me** shortcut, or run `run.ps1` and `stop.ps1`.

## What is in it

| Area | What it does |
|---|---|
| Dashboard | Mission tasks, agenda, closing deadlines, follow-ups, activity signal, local scratchpad |
| Opportunities | Real feed, one-click public-source setup, live sync progress, search, type/location/deadline filters, undated review queue, detail pages, page assistant |
| Trust | Deterministic scam analysis, quarantine queue, domain/company mismatch checks |
| Applications | Pipeline columns, search and next-step filters, status/touchpoint timeline, per-application notes, page assistant |
| Calendar | Deadline and reminder month view |
| Workspace | Uploaded documents, folders, extracted text, job-description requirement matching |
| Resume | Profile document, section editing, templates, ATS check, HTML/PDF/DOCX/TXT/JSON export |
| Hackathons | Persistent participation record, project/result/highlights, explicit "Add to resume" copy |
| Learning / Gap / Roadmap | Skills, evidence links, gap analysis, milestones and templates |
| Resources | Courses, articles, videos, repos and books with status and tags |
| Apps | Saved app shortcuts, categories, frequent-use ranking |
| Insights | Activity heatmap and totals from real source runs |
| Sources | Add/enable/sync connectors, schedules, per-source health and fallback |
| Settings | Theme, accent, background, font, radius, **text size**, grid/grain, provider setup |
| Copilot / Doctor | Agent console and deterministic diagnostics; live model calls require a provider you configure |

The text-size setting has four steps (Compact, Standard, Large, Extra large) and
is applied before paint through `--text-scale`. It scales type only; spacing and
layout stay put.

### Ask from a local model or a web connector (MCP)

Twelve read-only tools, same dispatch on both transports, so a model can help
draft a resume, suggest a roadmap, and analyse a job description against your
skills — without being handed your name, college, email, phone or notes, and
without any ability to write. See [docs/MCP.md](docs/MCP.md) for the full list
and the privacy rules.

Local (Claude Desktop / Claude Code) — `place-me mcp` over stdio:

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

Add `"--db", "/path/to/place-me.db"` before `mcp` when the database is not in the
default data directory. The server talks JSON-RPC 2.0 one message per line and
writes diagnostics only to stderr. There is no write tool and no outbound
request: the model sees the rows, not control of the app.

Web connectors (ChatGPT / Claude.ai) — set `PLACE_ME_MCP_TOKEN` in `.env`,
restart, publish only `POST /mcp` at a public HTTPS URL (Cloudflare Tunnel or
ngrok to the backend port; never `tailscale funnel` the whole app), then add
the connector URL with that bearer token. Unset token → `/mcp` answers 503.

### Connectors

The build can run 19 connector kinds. These public APIs need no key:

- **Remotive** - `https://remotive.com/api/remote-jobs?limit=100`
- **Arbeitnow** - `https://www.arbeitnow.com/api/job-board-api`
- **Remote OK** - `https://remoteok.com/api`
- **Jobicy** - `https://jobicy.com/api/v2/remote-jobs?count=50`
- **Himalayas** - `https://himalayas.app/jobs/api?limit=100`
- **Working Nomads** - `https://www.workingnomads.com/api/exposed_jobs/`

Quick-start also adds eight public RSS feeds and a curated catalogue of 12
official student-programme pages. The catalogue links to the publisher; it does
not copy eligibility or pricing claims.

Devfolio, MLH, and Internshala have no usable public JSON API, so their
connectors read the public pages the sites actually serve:

- **Devfolio** - the web app's search proxy, `POST /api/search/hackathons`.
- **MLH** - the Inertia `props.upcomingEvents` block on the season page.
- **Internshala** - the JSON-LD `ItemList` on a robots-permitted listing page,
  with a category page as fallback.

A source that fails still shows its last stored rows; the Sources page reports
the failure and the consecutive count rather than pretending the feed is empty.

Adding a source never enables fetching by itself. A source runs only after you
enable it and sync it (or its schedule becomes due).

## Data and privacy

- Database: `~/.local/share/place-me/place-me.db` unless overridden with
  `--db`.
- The database, WAL, SHM and backups are created mode `600`.
- API keys, when configured, are stored in the local SQLite file in plaintext.
  The API returns only a last-four hint; there is no keyring integration.
- There is no mock data in production. If a source cannot be reached, the UI
  says so instead of inventing rows.
- No model call happens until you configure a provider and grant consent.
- The optional app password is stored as a PBKDF2 hash in
  `<data dir>/app-lock.json` (mode `600`), not in the database. It is one
  password for this install, with no account, email or reset flow; see
  `docs/RUNBOOK.md` for recovery.
- Agent prompts hide your name, college, emails, phone numbers and profile
  links by default. Enabling "share personal details" in Settings is the only
  way to send them. Skills, goals and counts stay available.
- No telemetry or analytics is sent. Outbound requests are limited to enabled
  connectors, configured model providers and notification channels.

## Verify

```bash
cargo xtask verify          # fmt, clippy -D warnings, Rust tests
npm run typecheck
npm run build               # includes the no-mock gate
```

With the stack running, the browser smoke test checks every page in both themes
at 1440 px and 390 px, all four text sizes, the source setup path, and the
hackathon-to-resume flow:

```bash
PLACE_ME_BASE=http://127.0.0.1:3000 npm run check:smoke
```

## Run the two halves by hand

```bash
cargo build --release -p place-me-cli
./target/release/place-me --bind 127.0.0.1:4000 start

PLACE_ME_API_ORIGIN=http://127.0.0.1:4000 npm run build
PORT=3000 npm start
```

`PLACE_ME_API_ORIGIN` is baked in at **build** time by `next.config.ts`.
Changing it only when starting a production build does nothing.

For frontend development:

```bash
PLACE_ME_API_ORIGIN=http://127.0.0.1:4000 npm run dev
```

### Running beside another checkout

`run.sh` loads `.env`, then resolves the ports. The defaults are backend `4000`
and frontend `3000`. If either is busy, it moves to the next free port and prints
the actual URL instead of refusing to start.

Pin a checkout to its own ports and data directory with a local `.env`:

```bash
PLACE_ME_PORT=4100
PORT=3100
PLACE_ME_DATA_DIR=$HOME/.local/share/place-me-dev
PLACE_ME_CHROME_PROFILE=$HOME/.local/share/place-me-dev/chrome-profile
```

The Unix launchers read `.env`. On Windows, set the same values as environment
variables before running `install.ps1` or `run.ps1`; `run.ps1` does not
auto-select a free port.

To find or stop a process that is holding a port:

```bash
ss -ltnp | grep -E ':(3000|3100|4000|4100)\b'
lsof -nP -iTCP:3000 -sTCP:LISTEN
kill <PID>          # normal shutdown first
```

Only use `kill -9 <PID>` if the process does not exit after a normal `kill`.

For a single-host production install, use the bundle in `deploy/`: systemd
units, a Caddy TLS proxy, environment examples, and an update script. Read
`deploy/README.md` and `docs/PRODUCTION_CHECKLIST.md` before exposing a port.

## Updates

Linux/macOS:

```bash
./update.sh --check   # report whether the branch is behind (exit 10 = yes)
./update.sh --yes     # back up, pull, rebuild, restart
```

Windows:

```powershell
powershell -ExecutionPolicy Bypass -File .\update.ps1
```

The updater refuses to pull over tracked local changes, backs up the SQLite
database first, fast-forwards, rebuilds, and restarts. The in-app **Updates**
page shows the current commit and available commits. In-app apply is off unless
the process starts with `PLACE_ME_SELF_UPDATE=1`. Automatic updates are off by
default; opt in with `PLACE_ME_AUTO_UPDATE=1` and run
`scripts/auto-update.sh` from cron or a systemd timer.

## More documentation

- `docs/RUNBOOK.md` - ports, environment, database paths, verification and
  troubleshooting.
- `docs/architecture.md` - how the backend, trust engine and data layer fit
  together.
- `docs/API.md` - the HTTP surface.
- `docs/COPILOT.md` - the agent boundary, tool list, approvals and access
  groups.
- `docs/limitations.md` - measured gaps and honest limits.

## Known limits

- No agent provider is configured by default, so live model calls remain
  **not run**; the agent surfaces are stub-tested.
- Public source APIs can change shape or rate-limit without notice. A failed
  source is surfaced, not hidden.
- This is a single-user, loopback-first app. The optional app password is a
  local screen, not multi-user auth; there is no remote key management and no
  password recovery besides deleting `app-lock.json` as the OS user.
- Scanned-PDF OCR needs Tesseract and Poppler on `PATH`; they are not bundled.
- Windows builds are covered by CI, but the Windows installer and launcher have
  not been exercised end-to-end on a Windows machine here. Linux is the
  exercised desktop path.
