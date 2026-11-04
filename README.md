# Career OS

A local-first workspace for a student job search: opportunities, a deterministic
scam check, applications, deadlines, documents, resume, learning plan, and the
hackathons worth putting on a resume.

Two processes, one database:

- **Rust backend** (`crates/`) — Axum API, SQLite, connectors, trust rules,
  scheduling, resume rendering, agent tools.
- **Next.js frontend** (`app/`, `components/`, `lib/`) — the current UI, served
  on `:3000`, talking to the backend through one `/api/:path*` rewrite.

The frontend is the production UI. There is no mock mode and no fixture
transport in the shipped frontend.

## Download

<p align="center">
  <a href="https://github.com/Santhosh595/career-os/archive/refs/heads/main.zip">
    <img alt="Download Career OS" src="https://img.shields.io/badge/Download-Career%20OS-111111?style=for-the-badge&logo=github">
  </a>
  <a href="#install">
    <img alt="Install guide" src="https://img.shields.io/badge/Install-guide-2ea44f?style=for-the-badge&logo=gnubash">
  </a>
</p>

### Install

```bash
git clone https://github.com/Santhosh595/career-os.git ~/career-os
cd ~/career-os
./install.sh
```

The installer needs `git`, Rust (`cargo`), Node.js 20+, and npm. It stops with
the install command if one is missing rather than silently changing your system.
It installs dependencies, builds both halves, and starts them at
<http://127.0.0.1:3000>. The first run is empty: no demo rows, no source
enabled, no provider configured. The Opportunities empty state has a
**Set up & sync** button that creates the public student feeds and fetches them
in one action, with live per-source progress. Everything you create lives in
`~/.local/share/career-os` and is preserved by updates.

Already have the checkout? `./run.sh` is still the local equivalent. Use
`--foreground` to keep the installer in the terminal, or `--no-start` to install
without starting. The installer can also clone for you when run outside a
checkout, but that clone uses your configured git credentials.

### Desktop app

`install.sh` also adds a **Career OS** entry to the application menu and the
desktop when a display is available. Click it once:

- it starts the Rust backend and the Next.js frontend if they are not running,
- waits for both to answer, then
- opens the UI in a Chrome app window without an address bar.

Right-click the launcher for **Stop Career OS**, or run `career-os stop`. To
refresh the launcher after moving the checkout:

```bash
./scripts/install-desktop.sh
```

On XFCE you can also drag the desktop icon onto the panel, or right-click it and
choose **Add to panel**.

### Windows

The Windows scripts are included in the checkout:

```powershell
git clone https://github.com/Santhosh595/career-os.git $env:USERPROFILE\career-os
cd $env:USERPROFILE\career-os
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

`install.ps1` needs Git, Rust (MSVC toolchain), and Node.js 20+. It runs
`npm ci`, builds the release backend and the frontend, and writes **Career OS**
shortcuts to the desktop and Start menu. Clicking one starts both processes and
opens a Chrome or Edge app window. Data lives in
`%LOCALAPPDATA%\CareerOS\data`; updates never reset it.

```powershell
powershell -ExecutionPolicy Bypass -File .\stop.ps1
powershell -ExecutionPolicy Bypass -File .\update.ps1
```

The Windows backend builds and links as a native executable, and a Windows CI
job builds the backend, type-checks the frontend and runs the Rust tests. The
PowerShell launcher and updater have not been run end-to-end on Windows.
Scanned-PDF OCR needs Tesseract and Poppler on `PATH`; they are not bundled.

### Updates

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
the process starts with `CAREER_OS_SELF_UPDATE=1`. Automatic updates are off by
default; opt in with `CAREER_OS_AUTO_UPDATE=1` and run
`scripts/auto-update.sh` from cron or a systemd timer.

After the first install, the wrapper is available at `~/.local/bin/career-os`:

```bash
career-os status
career-os update
career-os stop
```

### Run the two halves by hand

```bash
# terminal 1
cargo build --release -p career-os-cli
./target/release/career-os --bind 127.0.0.1:4000 start

# terminal 2
CAREER_OS_API_ORIGIN=http://127.0.0.1:4000 npm run build
PORT=3000 npm start
```

`CAREER_OS_API_ORIGIN` is baked in at **build** time by `next.config.ts`.
Changing it only when starting a production build does nothing.

For frontend development:

```bash
CAREER_OS_API_ORIGIN=http://127.0.0.1:4000 npm run dev
```

For a single-host production install, use the bundle in `deploy/`: systemd
units, a Caddy TLS proxy, environment examples, and an update script. Read
`deploy/README.md` and `docs/PRODUCTION_CHECKLIST.md` before exposing a port.

## What is in it

| Area | What it does |
|---|---|
| Dashboard | Mission tasks, agenda, closing deadlines, follow-ups, activity signal, local scratchpad |
| Opportunities | Real feed, one-click public-source setup, live sync progress, search, type/location/deadline filters, undated review queue, detail pages, page assistant |
| Trust | Deterministic scam analysis, quarantine queue, domain/company mismatch checks |
| Applications | Pipeline columns, search and next-step filters, status/touchpoint timeline, per-application notes, page assistant |
| Browser apply | Visible-browser ATS form preparation; the reader checks and submits |
| Private browser | Separate LinkedIn/X session for the reader, with per-action agent approval |
| Calendar | Deadline and reminder month view |
| Workspace | Uploaded documents, folders, extracted text, job-description requirement matching |
| Resume | Profile document, section editing, templates, ATS check, HTML/PDF/DOCX/TXT/JSON export |
| Hackathons | Persistent participation record, project/result/highlights, explicit “Add to resume” copy |
| Content Studio | Weekly AI drafts plus a manual composer, image/video upload, queue, scheduled publishing, retry, API publish or prepared manual handoff |
| Learning / Gap / Roadmap | Skills, evidence links, gap analysis, milestones and templates |
| Resources | Courses, articles, videos, repos and books with status and tags |
| Apps | Saved app shortcuts, categories, frequent-use ranking |
| Insights | Activity heatmap and totals from real source runs |
| Sources | Add/enable/sync connectors, schedules, per-source health and fallback |
| Integrations | Gmail read-only OAuth connect, client credentials saved in the UI, encrypted local storage, explicit disconnect |
| Settings | Theme, accent, background, font, radius, **text size**, grid/grain, provider setup |
| Copilot / Doctor | Agent console and deterministic diagnostics; live model calls require a provider you configure |

The text-size setting has four steps (Compact, Standard, Large, Extra large) and
is applied before paint through `--text-scale`. It scales type only; spacing and
layout stay put.

### Connectors

The build can run 19 connector kinds. These public APIs need no key:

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

- **Devfolio** — the web app's search proxy, `POST /api/search/hackathons`.
- **MLH** — the Inertia `props.upcomingEvents` block on the season page.
- **Internshala** — the JSON-LD `ItemList` on a robots-permitted listing page,
  with a category page as fallback.

A source that fails still shows its last stored rows; the Sources page reports
the failure and the consecutive count rather than pretending the feed is empty.

Adding a source never enables fetching by itself. A source runs only after you
enable it and sync it (or its schedule becomes due).

## Data and privacy

- Database: `~/.local/share/career-os/career-os.db` unless overridden with
  `--db`.
- The database, WAL, SHM and backups are created mode `600`.
- API keys, when configured, are stored in the local SQLite file in plaintext.
  The API returns only a last-four hint; there is no keyring integration.
- Gmail OAuth client credentials and a token, if you connect one, are sealed
  with AES-256-GCM in the data directory beside a `0600` key file. Neither is
  returned by the API. Recent mail metadata can be read from the Integrations
  page; message bodies are not stored.
- There is no mock data in production. If a source cannot be reached, the UI
  says so instead of inventing rows.
- No model call happens until you configure a provider and grant consent.
- The optional app password is stored as a PBKDF2 hash in
  `<data dir>/app-lock.json` (mode `600`), not in the database. It is one
  password for this install, with no account, email or reset flow; see
  `docs/RUNBOOK.md` for recovery.
- Agent prompts hide your name, college, emails, phone numbers and profile
  links by default. Enabling “share personal details” in Settings is the only
  way to send them. Skills, goals and counts stay available.

## Verify

```bash
cargo xtask verify          # fmt, clippy -D warnings, Rust tests
npm run typecheck
npm run build               # includes the no-mock gate
```

With the stack running, the browser smoke test checks every page in both themes
at 1440 px and 390 px, all four text sizes, the new source kinds, and the
hackathon-to-resume flow:

```bash
CAREER_OS_BASE=http://127.0.0.1:3000 npm run check:smoke
```

## More documentation

- `docs/RUNBOOK.md` — ports, environment, database paths, verification and
  troubleshooting.
- `docs/architecture.md` — how the backend, trust engine and data layer fit
  together.
- `docs/API.md` — the HTTP surface.
- `docs/PRIVATE_BROWSER.md` — the private LinkedIn/X session workflow, approval
  path and security model.
- `docs/limitations.md` — measured gaps and honest limits.

## Known limits

- No agent provider is configured by default, so live model calls remain
  **not run**; the agent surfaces are stub-tested.
- Public source APIs can change shape or rate-limit without notice. A failed
  source is surfaced, not hidden.
- This is a single-user, loopback-first app. The optional app password is a
  local screen, not multi-user auth; there is no remote key management and no
  password recovery besides deleting `app-lock.json` as the OS user.
- Gmail connect is implemented, but inbox reading is not; a connected token does
  not yet produce application updates.
