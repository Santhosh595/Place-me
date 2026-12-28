<div align="center">

# Place Me

### A local-first workspace for your job search

Opportunities · Deterministic scam checks · Applications · Deadlines · Documents · Resume · Learning plan

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.6-blue.svg)](#)
[![Quick Start](https://img.shields.io/badge/Quick%20Start-One--line%20Install-orange.svg)](#quick-start)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](https://github.com/Santhosh595/place-me/pulls)
[![Twitter Share](https://img.shields.io/badge/Share%20on-Twitter-1DA1F2.svg?logo=twitter)](https://twitter.com/intent/tweet?url=https://github.com/Santhosh595/place-me&text=Check%20out%20Place%20Me%20-%20A%20local-first%20workspace%20for%20your%20job%20search%20with%20deterministic%20scam%20checks!)
![Rust](https://img.shields.io/badge/rust-1.82%2B-orange.svg)
![Node.js](https://img.shields.io/badge/node-20%20LTS-green.svg)
![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows-lightgrey.svg)
[![CI](https://github.com/Santhosh595/place-me/actions/workflows/ci.yml/badge.svg)](https://github.com/Santhosh595/place-me/actions/workflows/ci.yml)

<!-- TODO: add 2-3 screenshots near the top of the README (dashboard, opportunities/trust, resume) once captured. -->

<div align="center">
  <video src="assets/demo/place-me-promo.mp4" width="100%" controls autoplay muted loop>
    <p>Your browser does not support the video tag. <a href="assets/demo/place-me-promo.mp4">Watch the promo video here.</a></p>
  </video>
</div>


</div>

Place Me brings your entire student job search into one private workspace on your
own machine: real opportunities from public feeds, an explainable scam check,
an application pipeline, deadlines, documents, a resume builder, and a learning
plan — backed by a single local SQLite database.

**No demo data. No mock mode. No telemetry.** If a source can't be reached, the
app tells you instead of inventing rows. No model call happens until you
configure a provider and grant consent.

| | |
| --- | --- |
| **Real opportunities** | 19 connector kinds, one-click setup from the Opportunities empty state, live sync progress, and honest per-source health when a feed fails. |
| **Explainable trust checks** | Deterministic scam analysis, a quarantine queue, and domain/company mismatch checks. No black-box score. |
| **Your whole search, one place** | Application pipeline, document matching, resume builder with export, skills/gap/roadmap, hackathons, calendar, insights, and notifications. |
| **Private by design** | Loopback-first, optional app-lock password, and an MCP interface (12 read-only tools) that never hands a model your name, college, email, phone, or notes. |

## Contents

- [Quick start](#quick-start)
- [Features](#features)
- [How it works](#how-it-works)
- [Configuration](#configuration)
- [Backup (Google Drive, optional)](#backup-google-drive-optional)
- [Phone access (optional)](#phone-access-optional)
- [Data & privacy](#data--privacy)
- [Updating](#updating)
- [Development & verification](#development--verification)
- [Project structure](#project-structure)
- [Documentation](#documentation)
- [Contributing](#contributing)
- [Security](#security)
- [License](#license)

## Quick start

### One-line installer *(recommended)*

**Linux / macOS**

```bash
curl -fsSL https://raw.githubusercontent.com/Santhosh595/place-me/main/install.sh | bash
```

**Windows (PowerShell)**

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -Command "iwr -useb https://raw.githubusercontent.com/Santhosh595/place-me/main/install.ps1 | iex"
```

**Windows (Command Prompt)** — `.ps1` files can't run directly in CMD, so
either paste the exact same line above into CMD (it starts PowerShell for
you), or save [`install.cmd`](install.cmd) and run `install.cmd`. Same
installer, same live progress page.

When the installer pins a release tag (the default), it first downloads the
matching **prebuilt backend binary** and **prebuilt frontend bundle** from
the GitHub Release and verifies them against the release `SHA256SUMS` — no
Rust toolchain, C compiler, or frontend build needed (Node.js is still
needed to *run* the frontend). It clones the repo, creates a launcher,
starts the processes, and opens the app. If no verified asset is available
(offline, unknown arch, checksum mismatch), it falls back to installing the
toolchains and building from source. `PLACE_ME_NO_BINARY=1` forces the
from-source path.

On Linux/macOS it also opens a **live progress page** the moment it starts
(before anything is downloaded or built): step list, percentage, elapsed
time, and the install log tail, updating itself until it hands over to the
real app. The page exists so the download/build stretch never looks stuck.
No display, or no `python3`/`node` yet? The terminal shows the same steps
and the page is skipped silently.

- **Linux** — installs Git with the system package manager when needed;
  uses a portable Node.js under `~/.local/share/place-me/toolchain` when
  the system copy is missing or old. C build tools + Rust are installed
  only for the from-source fallback.
- **macOS** — portable Node.js when the system copy is missing or old.
  (Xcode Command Line Tools + Rust only for the from-source fallback.)
- **Windows** — installs Git and Node.js LTS with `winget` (Rust and the
  Visual Studio C++ build tools only for the from-source fallback);
  creates desktop and Start Menu shortcuts.

> **Unsigned binaries (macOS / Windows):** release binaries are not
> code-signed, so macOS Gatekeeper may warn on first launch and Windows
> SmartScreen may show a prompt. That is expected for an unsigned open-source
> binary — before proceeding, verify the download against the published
> checksums (`sha256sum -c SHA256SUMS`; the installer does this automatically
> for the backend binary). If the checksum matches, you can proceed on
> macOS via right-click → **Open** (or System Settings → Privacy & Security),
> and on Windows via **More info → Run anyway**. If the checksum does not
> match, do not run it — the installer will refuse it and build from source
> instead.

Default checkout: `~/place-me` (`%USERPROFILE%\place-me` on Windows). Override
with `PLACE_ME_DIR`. Installers pin to the **latest release tag** by default (override with
`PLACE_ME_REF=v0.1.1`), so a fresh install is reproducible instead of
tracking moving `main`.

> **First run:** the workspace starts empty — no demo rows, no sources enabled,
> no provider configured. Open **Opportunities** and choose **Set up & sync** to
> create the public student feeds and fetch them in one action, with live
> per-source progress.

**Installer options**

| Platform | Option | Effect |
| --- | --- | --- |
| Linux / macOS | `bash install.sh --foreground` | Keep both processes in this terminal |
| Linux / macOS | `bash install.sh --no-start` | Install and build only |
| Linux / macOS | `bash install.sh --no-open` | Start without opening a window |
| Windows | `.\install.ps1 -NoStart` | Install and build only |
| Windows | `.\install.ps1 -NoOpen` | Start without opening a window |

After installation (Linux/macOS), manage the app with the `place-me` wrapper:

```bash
place-me status     # what's running, on which ports
place-me update     # back up, pull, rebuild, restart
place-me stop       # shut both processes down
```

On Windows, use the **Place Me** shortcut, or run `run.ps1` / `stop.ps1`.

### Build from source (developers)

The one-line installer above is the fast path — it grabs the prebuilt
backend. Build from source only for development or hacking on the Rust
code. You'll need:

- **Rust** stable (MSRV 1.82 — see `rust-toolchain.toml`)
- **Node.js 20 LTS** + npm
- **Git** and a C compiler / build tools (for Rust dependencies)

```bash
git clone https://github.com/Santhosh595/place-me.git
cd place-me

# 1 — Backend: Rust API on 127.0.0.1:4000
cargo build --release -p place-me-cli
./target/release/place-me --bind 127.0.0.1:4000 start

# 2 — Frontend: Next.js UI on :3000  (second terminal)
npm ci
PLACE_ME_API_ORIGIN=http://127.0.0.1:4000 npm run build
PORT=3000 npm start
```

> [!IMPORTANT]
> `PLACE_ME_API_ORIGIN` can be set at **start** time: `middleware.ts`
> rewrites `/api/*` to the value in the frontend server's environment per
> request, so an existing build works on any backend port. The value baked
> in at build time by `next.config.ts` is only the fallback when the
> runtime variable is unset — which is why the same prebuilt frontend
> bundle can be shipped and pointed at any port.

### Running a second checkout side by side

`run.sh` loads `.env`, then resolves ports. Defaults are backend `4000` /
frontend `3000`; if either is busy it moves to the next free port and prints
the actual URL instead of refusing to start.

Pin a checkout to its own ports and data directory:

```bash
# .env
PLACE_ME_PORT=4100
PORT=3100
PLACE_ME_DATA_DIR=$HOME/.local/share/place-me-dev
PLACE_ME_CHROME_PROFILE=$HOME/.local/share/place-me-dev/chrome-profile
```

Unix launchers read `.env`. On Windows, set the same values as environment
variables before `install.ps1` / `run.ps1` (`run.ps1` does not auto-select a
free port).

Find (or stop) whatever is holding a port:

```bash
ss -ltnp | grep -E ':(3000|3100|4000|4100)\b'
lsof -nP -iTCP:3000 -sTCP:LISTEN
kill <PID>            # normal shutdown first; kill -9 only if it won't exit
```

For a single-host production install, use the bundle in [`deploy/`](deploy/):
systemd units, a Caddy TLS proxy, environment examples, and an update script.
Read [`deploy/README.md`](deploy/README.md) and
[`docs/PRODUCTION_CHECKLIST.md`](docs/PRODUCTION_CHECKLIST.md) before exposing
a port.

## Features

### 🏠 Home & planning

| Area | What it does |
| --- | --- |
| **Dashboard** | Mission tasks, agenda, closing deadlines, follow-ups, activity signal, local scratchpad |
| **Calendar** | Deadline and reminder month view |
| **Notifications** | In-app inbox for deadlines and source activity |
| **Profile** | Personal details, targets, and preferences in one hub |

### 🔎 Find opportunities you can trust

| Area | What it does |
| --- | --- |
| **Opportunities** | Real feed, one-click public-source setup, live sync progress, search, type/location/deadline filters, undated review queue, detail pages, page assistant |
| **Trust** | Deterministic scam analysis, quarantine queue, domain/company mismatch checks |
| **Sources** | Add / enable / sync connectors, schedules, per-source health and fallback |

### 📂 Track, apply, and document

| Area | What it does |
| --- | --- |
| **Applications** | Pipeline columns, search and next-step filters, status/touchpoint timeline, per-application notes, page assistant |
| **Workspace** | Uploaded documents, folders, extracted text, job-description requirement matching |
| **Resume** | Profile document, section editing, templates, ATS check, HTML/PDF/DOCX/TXT/JSON export |
| **Hackathons** | Persistent participation record — project, result, highlights, explicit “Add to resume” |
| **Insights** | Activity heatmap and totals from real source runs |

### 🎓 Grow into the role

| Area | What it does |
| --- | --- |
| **Learning / Gap / Roadmap** | Skills, evidence links, gap analysis, milestones and templates |
| **Resources** | Courses, articles, videos, repos and books with status and tags |
| **Apps** | Saved app shortcuts, categories, frequent-use ranking |

### ⚙️ System

| Area | What it does |
| --- | --- |
| **Settings** | Theme, accent, background, font, radius, **text size**, grid/grain, **custom wallpaper library + glass controls**, provider setup, phone access, notifications, **Google Drive backup**, **MCP server status + copyable connector configs** |
| **Copilot / Doctor** | Agent console and deterministic diagnostics; left chat-history panel, right Access rail that auto-hides on interaction; live model calls require a provider you configure |
| **Updates** | Current commit, available commits, and optional in-app apply |

> The **text-size** setting has four steps (Compact, Standard, Large, Extra
> large), applied before paint through `--text-scale`. It scales type only —
> spacing and layout stay put.
>
> **Appearance Studio** also carries a wallpaper layer: built-in gradients or
> your own uploads (downscaled, saved as a selectable/deletable library),
> with fit/position, dim, glass opacity/blur, and optional borders/shadows.
> Everything persists locally and resets with the panel — no layout changes.

### Connectors at a glance

The build can run **19 connector kinds**. These public APIs need no key:

- **Remotive** — `https://remotive.com/api/remote-jobs?limit=100`
- **Arbeitnow** — `https://www.arbeitnow.com/api/job-board-api`
- **Remote OK** — `https://remoteok.com/api`
- **Jobicy** — `https://jobicy.com/api/v2/remote-jobs?count=50`
- **Himalayas** — `https://himalayas.app/jobs/api?limit=100`
- **Working Nomads** — `https://www.workingnomads.com/api/exposed_jobs/`

Quick-start also adds eight public RSS feeds and a curated catalogue of 12
official student-programme pages. The catalogue links to the publisher; it does
not copy eligibility or pricing claims.

Devfolio, MLH, and Internshala have no usable public JSON API, so their
connectors read the public pages the sites actually serve:

- **Devfolio** — the web app's search proxy, `POST /api/search/hackathons`
- **MLH** — the Inertia `props.upcomingEvents` block on the season page
- **Internshala** — the JSON-LD `ItemList` on a robots-permitted listing page,
  with a category page as fallback

A source that fails still shows its last stored rows; the Sources page reports
the failure and the consecutive count rather than pretending the feed is empty.
Adding a source never enables fetching by itself — a source runs only after you
enable it and sync it (or its schedule becomes due). See
[`docs/CONNECTORS.md`](docs/CONNECTORS.md) for the full list.

### Ask a model about your workspace (MCP)

Twelve **read-only** tools with the same dispatch on both transports, so a model
can help draft a resume, suggest a roadmap, and analyse a job description
against your skills — without ever seeing your name, college, email, phone, or
notes, and without any ability to write. See [`docs/MCP.md`](docs/MCP.md) for
the full list and privacy rules.

**Local (Claude Desktop / Claude Code)** — `place-me mcp` over stdio:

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

Add `"--db", "/path/to/place-me.db"` before `mcp` when the database isn't in
the default data directory. The server speaks JSON-RPC 2.0, one message per
line, diagnostics to stderr only. There is no write tool and no outbound
request: the model sees the rows, not control of the app.

**Web connectors (ChatGPT / Claude.ai)** — set `PLACE_ME_MCP_TOKEN` in `.env`,
restart, publish only `POST /mcp` at a public HTTPS URL (Cloudflare Tunnel or
ngrok to the backend port; never `tailscale funnel` the whole app), then add
the connector URL with that bearer token. Unset token → `/mcp` answers 503
(disabled).

**Settings → MCP** shows all of this in-app: on/off state, the exact endpoint
URL, the 12 tool names, and copyable stdio/HTTP configs. The token value is
never displayed — snippets use `Bearer <your PLACE_ME_MCP_TOKEN>`. With no
public HTTPS origin configured, the panel says so plainly (publish one under
Settings → Phone access first) instead of offering a loopback URL a cloud
service cannot use.

## How it works

Two processes, one database:

- **Rust backend** (`crates/`) — Axum API, SQLite storage, connectors, trust
  rules, scheduling, resume rendering, and agent tools.
- **Next.js frontend** (`app/`, `components/`, `lib/`) — the production UI on
  `:3000`, talking to the backend through a single `/api/:path*` rewrite. No
  mock mode, no fixture transport in the shipped frontend.

```mermaid
flowchart LR
    U["Browser / phone PWA"] --> N["Next.js frontend :3000"]
    N -->|"/api/* rewrite"| A["Rust API :4000"]
    A --> DB[("SQLite")]
    A --> C["Public connectors<br/>(only when enabled)"]
    A -.->|"only if you configure<br/>a provider + consent"| M["Model provider"]
    X["Claude / ChatGPT connector"] -->|"MCP, read-only"| A
```

Full walkthrough: [`docs/architecture.md`](docs/architecture.md).

## Configuration

Copy the template and set what you need — every value is optional:

```bash
cp .env.example .env
```

With nothing set, the backend runs on loopback `:4000` with a SQLite file in
the per-OS data directory, timezone `Asia/Kolkata`, and no sources enabled.
Frontend-only variables (`PLACE_ME_API_ORIGIN`, `PORT`, `PLACE_ME_BASE`) belong
in `.env.local` — see the comments in [`.env.example`](.env.example).

| Variable | Purpose |
| --- | --- |
| `PLACE_ME_DATA_DIR` | Data directory override (database, logs, app-lock file) |
| `PLACE_ME_PORT` / `PLACE_ME_BIND` | Backend port / bind address (default `127.0.0.1:4000`) |
| `API_KEY` | Required in production; without it, only loopback is accepted. The bundled Next proxy attaches it as a bearer token to `/api/*`, so the browser never sees it |
| `PLACE_ME_MCP_TOKEN` | Bearer token for `POST /mcp` (unset → endpoint disabled, 503) |
| `PLACE_ME_PUBLIC_ORIGIN` | Exact HTTPS origin for phone access via Tailscale Serve (unset → loopback only) |
| `PLACE_ME_LLM_CONSENT` | Must be `1` before offer text may leave the machine for the trust LLM |
| `PLACE_ME_SELF_UPDATE` | `1` enables the in-app **Update now** button |
| `PLACE_ME_AUTO_UPDATE` | `0` (off by default; `1` + `scripts/auto-update.sh` on a timer opts in) |

Secrets are read from the environment only and never logged. Never commit a
real `.env` — it's git-ignored; [`.env.example`](.env.example) is the template.

### Phone alerts (ntfy)

The in-app inbox works with no configuration. For alerts that reach your
phone when Place Me is closed, set an [ntfy](https://ntfy.sh) topic in `.env`
and restart the backend:

```bash
NTFY_URL=https://ntfy.sh
NTFY_TOPIC=choose-a-long-random-topic
```

Subscribe to the same topic in the ntfy app (Android/iOS), then send a test
from Settings → Notifications, or `POST /api/notify/test` with
`{"channel":"ntfy"}`. Deliveries are recorded under `/api/deliveries`.
Choose an unguessable topic: public ntfy servers treat the topic name as
the address. For private delivery, point `NTFY_URL` at your own ntfy server.

## Backup (Google Drive, optional)

Settings → **Backup** keeps an encrypted copy of your database and `secret.key`
in a “Place Me Backups” folder in your own Google Drive. The bundle is
encrypted with a passphrase you choose (never stored), so the Drive copy is
useless to anyone who finds it without it. One-time setup: create a free
“Desktop app” OAuth client in Google Cloud Console (the panel walks through
it), paste the Client ID + Secret, then click **Connect Google Drive** and
sign in — Google needs every app to register its own client, so there is no
generic sign-in button to borrow. After that: **Back up now** whenever you
like, with a weekly/monthly cadence marker for when one is due. The five
newest backups are kept; older ones are pruned.

On a new machine: install Place Me, connect the same Drive, pick the newest
backup, enter the passphrase to verify + stage it, then **Apply restore** —
the app stops, backs up whatever database is there, swaps in the staged one,
and restarts. A `.pmbak` file downloaded earlier (or carried on USB) restores
the same way. Losing the passphrase means losing the backup: there is no
recovery by design.

## Phone access (optional)

Place Me is loopback-first. To use it from your phone, open **Settings → Phone
access**: a wizard publishes this install on your own tailnet via Tailscale
Serve — password first, then install → sign-in → permission → publish, each
step re-detected by probing the machine, never assumed.

Publish only through Tailscale Serve on your tailnet (`https://…ts.net`) —
never `tailscale funnel`, never the backend port directly. Full flow,
lost-phone steps, and troubleshooting:
[`docs/REMOTE_ACCESS.md`](docs/REMOTE_ACCESS.md).

## Data & privacy

- **Your database** — `~/.local/share/place-me/place-me.db` unless overridden
  with `--db` / `PLACE_ME_DATA_DIR`. Database, WAL, SHM, and backups are
  created mode `600`.
- **Provider API keys** are sealed (ChaCha20-Poly1305) in the local
  SQLite file under a random master key in `<data dir>/secret.key`
  (mode `600`), so a copied database alone reveals nothing. Backups
  must ship `secret.key` beside the `.db` file or keys cannot be read
  back. The API returns only a last-four hint; no OS keyring.
- **No mock data in production.** Unreachable sources say so in the UI.
- **No model calls** until you configure a provider and grant consent.
- **App password** (optional) is a PBKDF2 hash in `<data dir>/app-lock.json`
  (mode `600`), not in the database — one password for this install, no
  account/email/reset flow (recovery in [`docs/RUNBOOK.md`](docs/RUNBOOK.md)).
- **Agent prompts** hide your name, college, emails, phone numbers, and
  profile links by default. “Share personal details” in Settings is the only
  way to send them; skills, goals, and counts stay available.
- **Cloud backups are app-scoped.** The Drive grant is `drive.appdata` only
  (the “Place Me Backups” folder this app created — nothing else in your
  Drive), uploads are passphrase-encrypted before they leave the machine,
  and the refresh token is sealed like provider keys. Disconnecting in
  Settings forgets it locally; revoke the grant in your Google account to
  cut it off entirely.
- **No telemetry.** Outbound requests are limited to enabled connectors,
  configured model providers, notification channels, and — only after you
  connect it — Google Drive backup endpoints.

## Updating

**Linux / macOS**

```bash
./update.sh --check   # is this branch behind? (exit 10 = yes)
./update.sh --yes     # back up, pull, rebuild, restart
```

**Windows**

```powershell
powershell -ExecutionPolicy Bypass -File .\update.ps1
```

The updater refuses to pull over tracked local changes, backs up the SQLite
database first, fast-forwards, rebuilds, and restarts. The in-app **Updates**
page shows the current commit and what's available. In-app apply stays off
unless started with `PLACE_ME_SELF_UPDATE=1`; automatic updates stay off
unless you opt in with the Updates-page toggle or `PLACE_ME_AUTO_UPDATE=1` + a cron/systemd timer. Default: off.

**Restore** (the other half of the same discipline) is `./restore.sh
<staging-dir>` / `restore.ps1`: it stops the stack, keeps timestamped
`.pre-restore` copies of the current database and `secret.key`, deletes the
old WAL/SHM sidecars, swaps in the staged files from Settings → Backup, and
restarts — restarting the previous stack if anything fails midway.

## Development & verification

```bash
cargo xtask verify    # fmt + clippy -D warnings + Rust tests (what CI runs)
npm run typecheck
npx eslint app components lib tests/unit
npm run test:unit     # unit tests, incl. Backup/MCP panel coverage
npm run check:wire-contract   # 13 audited shapes vs the Rust contract
npm run build         # includes the no-mock gate
```

With the stack running, the browser smoke test covers every page in both
themes at desktop (1440px) and phone (390px) widths, all four text sizes, the
source-setup path, and the hackathon-to-resume flow:

```bash
PLACE_ME_BASE=http://127.0.0.1:3000 npm run check:smoke
```

Measured results and honest gaps (e.g. the Windows installer path) live in
[`docs/TESTING.md`](docs/TESTING.md). Hold new work to the same standard:
report what you actually ran, label anything not exercised as such. CI runs
the same gate on Linux (including an MSRV 1.82 compile check) plus a native
Windows build — see [`.github/workflows/ci.yml`](.github/workflows/ci.yml).

## Project structure

```text
place-me/
├── app/                  # Next.js App Router pages (UI routes)
├── components/           # Shared UI components and feature panels
├── lib/                  # API client, helpers, per-page help text
├── crates/               # Rust backend workspace
│   ├── api/              #   Axum HTTP API (:4000)
│   ├── cli/              #   `place-me` binary (start, mcp, …)
│   ├── core/             #   Config and shared types
│   ├── db/               #   SQLite storage
│   ├── connectors/       #   Public-source ingest
│   ├── trust/            #   Deterministic trust / scam rules
│   ├── analyze/          #   Offer analysis (incl. PDF/OCR extract)
│   ├── agent/            #   Copilot tool dispatch
│   ├── pipeline/         #   Ingest pipeline
│   ├── jobs/             #   Scheduling
│   ├── notify/           #   Notification adapters
│   └── xtask/            #   Repo verification tasks (cargo xtask verify)
├── docs/                 # User and developer documentation
├── deploy/               # systemd + Caddy production bundle
├── scripts/              # Helper scripts (e.g. auto-update)
├── tests/                # Browser smoke test
├── install.sh / install.ps1
├── run.sh / run.ps1
├── update.sh / update.ps1
└── restore.sh / restore.ps1   # apply a staged backup (Settings → Backup)
```

## Documentation

| Document | Contents |
| --- | --- |
| [`docs/RUNBOOK.md`](docs/RUNBOOK.md) | Ports, environment, database paths, verification, troubleshooting |
| [`docs/architecture.md`](docs/architecture.md) | Backend, trust engine, and data layer |
| [`docs/API.md`](docs/API.md) | The HTTP surface |
| [`docs/MCP.md`](docs/MCP.md) | MCP tools (stdio + HTTP), privacy rules, connector setup |
| [`docs/CONNECTORS.md`](docs/CONNECTORS.md) | Connector kinds, feeds, and source behaviour |
| [`docs/REMOTE_ACCESS.md`](docs/REMOTE_ACCESS.md) | Phone access via Tailscale Serve; lost-phone steps |
| [`docs/COPILOT.md`](docs/COPILOT.md) | Agent boundary, tool list, approvals, access groups |
| [`docs/PAGE_AGENT.md`](docs/PAGE_AGENT.md) | Per-page assistant behaviour |
| [`docs/DEPLOY.md`](docs/DEPLOY.md) | Production deployment |
| [`docs/PRODUCTION_CHECKLIST.md`](docs/PRODUCTION_CHECKLIST.md) | Checklist before exposing a port |
| [`docs/TESTING.md`](docs/TESTING.md) | Measured verification results and honest gaps |

## Contributing

Thanks for considering a contribution — bug reports, documentation fixes, new
connectors, and small well-tested features are all welcome. The bar is simple:
keep Place Me **local-first, private, and honest**. No fake data, no fabricated
success states, and no parallel app or second server for a feature that
belongs in the existing one.

1. **Fork & branch** — one focused change per PR; keep it small and explainable.
2. **Run the checks** for the area you touched:

   ```bash
   cargo xtask verify   # Rust changes
   npm run typecheck    # frontend changes
   npm run build        # frontend changes (includes the no-mock gate)
   ```
3. **Open the PR** describing what changed and what you actually ran. If you
   couldn't exercise a platform (e.g. Windows, macOS), say so plainly.
4. **Never commit** secrets, `.env` files, databases, or build output.

**Reporting bugs:** include your OS, exact reproduction steps, expected vs.
actual behaviour — and redact tokens/personal details from any logs. Large
features are best discussed in an issue first. Please be respectful to other
contributors.

## Security

- Place Me is **single-user and loopback-first**. The app password is a local
  screen, not multi-user auth; recovery means deleting `app-lock.json` as the
  OS user ([`docs/RUNBOOK.md`](docs/RUNBOOK.md)).
- Set an app-lock password or `API_KEY` **before** exposing the app beyond
  loopback. The server refuses to boot on a public origin without one.
- Never publish the backend port directly; never `tailscale funnel` the whole
  app. Phone access goes through Tailscale Serve on your own tailnet
  ([`docs/REMOTE_ACCESS.md`](docs/REMOTE_ACCESS.md)).
- Keep `.env`, databases, and backups out of git (git-ignored by default) —
  check `git status` before committing.
- **Found a vulnerability?** Contact the maintainer privately first. Please
  don't post exploit details, credentials, or personal data in a public issue.

## License

MIT — see [`LICENSE`](LICENSE). Copyright © 2026 Place Me contributors.
