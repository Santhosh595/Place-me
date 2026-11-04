# RUNBOOK — running Career OS

The app is two processes: a Rust backend and a Next.js frontend. `run.sh` starts
both, in order, and stops both on Ctrl-C.

## Fresh install

```bash
git clone https://github.com/Santhosh595/career-os.git ~/career-os
cd ~/career-os
./install.sh
```

The installer runs `npm ci`, builds the release backend and the production
frontend, then starts both. It needs `git`, Rust, Node.js 20+ and npm. It does
not seed demo rows, enable a source, or configure a provider. `CAREER_OS_DIR`
changes the clone location when the installer is run outside a checkout;
`--foreground` keeps it in the terminal; `--no-start` installs and builds only.

## Desktop launcher

On a desktop session, `install.sh` writes a **Career OS** entry to the
application menu and the desktop. The entry runs `bin/career-os-app`, which
starts both processes on demand, waits for health, and opens the UI in a Chrome
app window. Refresh the entry after moving the checkout:

```bash
./scripts/install-desktop.sh
```

The launcher is only a front end for the same `run.sh` stack; `career-os stop`
still stops both processes.

Add `--autostart` to start Career OS at login as well as adding the menu entry:

```bash
./scripts/install-desktop.sh --autostart
```

That writes `${XDG_CONFIG_HOME:-~/.config}/autostart/career-os.desktop`, creates
`${CAREER_OS_DATA_DIR:-~/.local/share/career-os}` with mode `700`, and leaves the
repository untouched. Remove the autostart file to turn login startup off.

## A second checkout

To run a second checkout beside the first, give it its own data directory,
ports and browser profile. Nothing in the repository assumes one instance.

```bash
export CAREER_OS_DATA_DIR="$HOME/.local/share/career-os-dev"
export CAREER_OS_PORT=4100
export PORT=3100
./run.sh
```

The browser profile must differ too. `bin/career-os-app` reads
`CAREER_OS_CHROME_PROFILE`; without it, two instances on `127.0.0.1` share the
same cookies. Cookies are scoped by host, not port, so signing into one app
lock would overwrite the other's session.

## App lock and personal data

The app password is optional. Settings → **App lock** enables it, changes it, or
removes it. It is one shared password for this machine, not an account system;
there is no email, reset flow or recovery code.

- The hash lives in `<data dir>/app-lock.json` with mode `600`.
- A browser session lasts about twelve hours in an HttpOnly, SameSite=Strict
  cookie. `POST /auth/logout` drops this browser's session.
- If the password is forgotten, stop the app and delete `app-lock.json` while
  logged in as the same OS user. Anyone who can read that file can already read
  the database.
- The lock is only a screen for people who use the same desktop session. Keep
  the backend on `127.0.0.1` or put TLS and real authentication in front before
  exposing it to a network.
- Personal details are hidden from agent prompts by default. Settings → Agent
  settings → **Let the agent see personal details** is opt-in. While off, names,
  colleges, emails, phone numbers and profile links are redacted; skills, goals
  and counts remain available.
From a checkout, the equivalent is:

```bash
./run.sh
```

`run.sh` will:

1. build the Rust backend (`cargo build --release -p career-os-cli`),
2. start it on `127.0.0.1:4000`, creating and migrating SQLite on first use,
3. run `npm ci` if `node_modules` is absent,
4. `npm run build` the frontend (including the no-mock gate),
5. start the frontend on `127.0.0.1:3000`.

Open <http://127.0.0.1:3000>.

## First sync

A fresh database has zero source rows, so `POST /sources/sync-all` has nothing
to queue. The Opportunities empty state therefore calls
`POST /sources/quick-start` instead: it creates the public connectors
(Internshala, SimplifyJobs, Unstop, Devfolio, Devpost, MLH, CTFtime, Remotive,
Arbeitnow, Remote OK, Resourify), re-enables any of those that were switched
off, and queues one sync for each. The page then polls
`GET /pipeline/sources` every 1.2 seconds, counts sources whose `lastRunAt`
changed, and reloads rows as each one finishes. The banner stops after all
sources answer or after three minutes, whichever comes first.

`POST /sources/sync-all` still respects the reader's switches and is the right
call once sources exist. `quick-start` never touches a non-public connector and
never overwrites a config the reader supplied.

## Windows

The checkout includes `install.ps1`, `run.ps1`, `stop.ps1`, and `update.ps1`.
`install.ps1` runs `npm ci`, builds the release backend and frontend, and writes
desktop and Start-menu shortcuts. `run.ps1` starts both processes, waits for
`/health` and `/`, then opens a Chrome or Edge app window. Data is stored in
`%LOCALAPPDATA%\CareerOS\data` and is preserved by `update.ps1`.

The Windows backend cross-compiles and links as a PE32+ executable, and a
Windows CI job builds and tests the checkout. The PowerShell launcher and
updater have not been exercised end-to-end on a Windows machine.

## Ports

| Service | Address | Notes |
|---|---|---|
| Backend | `127.0.0.1:4000` | must match `CAREER_OS_API_ORIGIN` |
| Frontend | `127.0.0.1:3000` | override with `PORT` |

If either port is already in use, `run.sh` refuses immediately and names the
process holding it rather than half-starting.

`run.sh` writes `${CAREER_OS_DATA_DIR}/run.pid` (the supervisor) and `run.pids`
(the two children). Update and stop commands only signal PIDs from those files,
and only after checking the process command line. It never kills by name.

## Updating

```bash
./update.sh --check   # exit 10 means the branch is behind
./update.sh --yes     # back up, pull, rebuild, restart
```

The updater:

1. fetches and refuses to continue if tracked files are modified,
2. writes a timestamped SQLite backup to the data directory's `backups/`,
3. stops only the PIDs recorded by `run.sh`,
4. fast-forwards the current branch (`git pull --ff-only`),
5. reinstalls dependencies when `package-lock.json` changed,
6. rebuilds the release backend and the frontend,
7. starts a fresh stack and waits for `/health` and `/`.

The database and user files are never deleted or replaced.

In-app apply is disabled unless the process starts with
`CAREER_OS_SELF_UPDATE=1`. The **Updates** page always reports the current
commit and available commits and shows the manual command.

Automatic updates are off by default. To opt in, run from cron or a systemd
timer:

```bash
CAREER_OS_AUTO_UPDATE=1 CAREER_OS_UPDATE_INTERVAL=21600 scripts/auto-update.sh
```

It checks first and applies only when behind. `CAREER_OS_UPDATE_INTERVAL` is in
seconds (default 21600, six hours).

## Environment

Every value in `.env.example` is optional and commented out. With no `.env`, the
app runs on loopback with SQLite in the per-OS data directory, timezone
`Asia/Kolkata`, and no sources enabled.

| Variable | Default | Meaning |
|---|---|---|
| `CAREER_OS_PORT` | `4000` | backend port |
| `CAREER_OS_BIND` | `127.0.0.1:4000` | backend bind address |
| `CAREER_OS_DATA_DIR` | per-OS | overrides the data directory |
| `CAREER_OS_TIMEZONE` | `Asia/Kolkata` | deadline-window timezone |
| `CAREER_OS_CLOSING_SOON_DAYS` | `7` | closing-soon window |
| `CAREER_OS_API_ORIGIN` | `http://127.0.0.1:4000` | **build-time** frontend proxy target |
| `CAREER_OS_AUTO_UPDATE` | `0` | opt-in automatic updates |
| `CAREER_OS_UPDATE_INTERVAL` | `21600` | seconds between auto-update checks |
| `CAREER_OS_SELF_UPDATE` | `0` | enables the in-app apply button |
| `CAREER_OS_REPO_DIR` | process cwd | checkout inspected by `/updates` |
| `PORT` | `3000` | frontend port |
| `API_KEY` | unset | required in production; unset means loopback-only |
| `GITHUB_TOKEN` | unset | optional; GitHub works unauthenticated at a lower limit |
| `TELEGRAM_BOT_TOKEN` / `TELEGRAM_CHAT_ID` | unset | digest delivery |
| `CAREER_OS_NOTIFY_DAILY_DIGEST_HOUR` | `8` | local hour the daily digest is sent |
| `CAREER_OS_NOTIFY_WEEKLY_DIGEST_HOUR` | `9` | local hour the weekly digest is sent |
| `CAREER_OS_NOTIFY_DAILY_DIGEST_WEEKDAY` | `7` | ISO weekday for the weekly digest, 1 = Monday … 7 = Sunday |
| `CAREER_OS_NOTIFY_QUIET_HOURS_START` / `_END` | `23` / `7` | local quiet window; no digest is sent inside it |
| `CAREER_OS_NOTIFY_DEDUPE_WINDOW_SECS` | `3600` | per-channel window in which an identical digest is not resent |
| `CAREER_OS_NOTIFY_NTFY_TOPIC` | unset | ntfy topic; `NTFY_URL` supplies the server |
| `CAREER_OS_NOTIFY_ENABLED` | `true` | set `false` to stop all digest sends without deleting credentials |
| `GOOGLE_CLIENT_ID` / `GOOGLE_CLIENT_SECRET` | unset | optional Gmail OAuth client; a pair saved in the UI overrides these |
| `GOOGLE_REDIRECT_URI` | loopback callback | optional Gmail redirect override |
| `CAREER_OS_FRONTEND_URL` | `http://127.0.0.1:3000` | where the Gmail callback returns |
| `DEVTO_API_KEY` | unset | optional Dev.to publishing |
| `HASHNODE_TOKEN` / `HASHNODE_PUBLICATION_ID` | unset | optional Hashnode publishing |
| `LINKEDIN_ACCESS_TOKEN` / `LINKEDIN_AUTHOR_URN` | unset | optional LinkedIn text/image/video publishing |
| `LINKEDIN_API_VERSION` | `202610` | optional LinkedIn versioned API header |
| `X_ACCESS_TOKEN` | unset | optional X text/image/video publishing |
| `CAREER_OS_BASE` | `http://127.0.0.1:3000` | target for `npm run check:smoke` |

### Email reminders

Set `SMTP_HOST`, `SMTP_PORT`, `SMTP_USERNAME`, `SMTP_PASSWORD`, `SMTP_FROM` and
`CAREER_OS_NOTIFY_EMAIL` to enable delivery. Port 587 uses STARTTLS, 465 uses
implicit TLS, and other ports negotiate opportunistically. The worker checks
queued reminders on every tick; without these values the reminder stays queued
and the agent says delivery is pending.

### Digests

The digest scheduler runs beside the worker. In the configured local hour it
builds the same payload as `GET /digest`, skips an empty digest or quiet hours,
and sends to every configured channel (Telegram, SMTP, Discord, ntfy). Identical
payloads are suppressed per channel for `CAREER_OS_NOTIFY_DEDUPE_WINDOW_SECS`;
attempts, including failures, appear in `GET /deliveries`. Weekly wins if its
hour and weekday collide with the daily hour. Local delivery and dedupe were
measured against an ntfy listener; real provider round trips still need
credentials.

### Gmail (optional)

Create a Google Cloud project, enable the Gmail API, and create an OAuth client
of type **Desktop app**. Open **Integrations** and save the client ID and secret
there; a stored pair overrides `GOOGLE_CLIENT_ID` / `GOOGLE_CLIENT_SECRET` and
needs no restart. Then press **Connect Gmail**. The callback defaults to
`http://127.0.0.1:4000/integrations/gmail/callback`; a custom redirect must be
an `http` loopback URL ending in `/integrations/gmail/callback`. The client pair
is sealed in `gmail-credentials.bin`; the token is sealed in `gmail-token.bin`;
both use `gmail-token.key` (mode `0600` on Unix). **Disconnect** removes the
token and keeps the key while saved credentials remain. **Recent mail** reads
message headers and snippets on demand; an access token within 60 seconds of
expiry is refreshed and persisted. The OAuth exchange and refresh have not been
run against Google in this environment because no client credentials are
configured.

### `CAREER_OS_API_ORIGIN` is read at BUILD time

`next.config.ts` is evaluated during `next build`; the catch-all rewrite is
frozen into the output. Exporting the variable only when starting does nothing.

```bash
CAREER_OS_API_ORIGIN=http://127.0.0.1:4000 npm run build
PORT=3000 npm start
```

## Where the data lives

Default database path:

```text
~/.local/share/career-os/career-os.db
```

Override with `--db`:

```bash
./target/release/career-os --db /path/to/my.db --bind 127.0.0.1:4000 start
```

The database file, WAL, SHM and new backups are mode `600`.

## Backend commands

```bash
./target/release/career-os --help
./target/release/career-os start
./target/release/career-os doctor
./target/release/career-os sync
./target/release/career-os verify
./target/release/career-os backup ~/backups/
```

After `install.sh`, the wrapper is on `~/.local/bin`:

```bash
career-os status
career-os update
career-os stop
career-os open
```

`seed-demo` exists and writes demo rows. Do not run it against a database you
care about.

## Verifying an install

```bash
cargo xtask verify      # fmt + clippy -D warnings + Rust tests
npm run typecheck
npm run build           # includes the no-mock gate
```

With the stack running:

```bash
CAREER_OS_BASE=http://127.0.0.1:3000 npm run check:smoke
```

The smoke test covers every page in dark/light at 1440 px and 390 px, checks
horizontal overflow and page/console errors, verifies all four text sizes by
their computed font size, confirms the Remotive/Arbeitnow/Remote OK kinds are
advertised, and drives create → Add to resume → delete for a hackathon.

## Troubleshooting

| Symptom | Cause |
|---|---|
| `FATAL: frontend port 3000 is already in use` | another `next-server` is running; `ss -ltnp \| grep :3000` |
| every page shows `Application error`, 400 on `/_next/static/chunks/*` | the running server predates the last build; restart the frontend |
| frontend 200 but all data empty | backend on `:4000` is down or uses a different `--db`; check `/health` |
| sync all is disabled | no source is enabled; use **Set up & sync** on Opportunities or **Set up public sources** on Sources |
| a source is `failing` | open Sources; the last error and consecutive-failure count are shown |
| `cargo: no such command: xtask` | run from the repo root with `.cargo/config.toml` present |
| page renders unstyled | the production build was overwritten or not restarted; rerun `npm run build` and restart |
| Copilot says the model ran out of output tokens | the provider stopped at its cap; lower the task scope, set a shorter focus, or use a model with more output room |
| Copilot says the operation timed out | raise the provider timeout in Settings (5–600 s); a measured free gateway goal call took 73 s, so 180 s is a sane floor |
| `free 4` provider test works but a direct model id returns 404 | free aliases are routing names; keep the alias the gateway accepts |
| Copilot says web research is limited to two calls | that is the per-task cap; ask a narrower question or start a new task after reading the results |
| Web research returns nothing useful | the tool covers Remotive and Arbeitnow only; try a shorter role name (`SOC analyst`, not a sentence), or turn Web research off and answer from local data |
| Web research says a job board did not answer | the two public APIs are rate-limited or down; the run keeps the other board's results. Do not retry in a loop |
| a run shows `interrupted` | the process restarted mid-run; the transcript is kept, start a new task |
| the transcript does not move while the agent works | scroll to the bottom, or press **Latest**; auto-follow stops when you scroll up |

## Not implemented

- Multi-user auth, roles and remote key storage.
- Live model calls without a provider you configure.
- Keyring-backed secret storage; API keys are plaintext in the local SQLite file.
- Reading Gmail messages or acting on them. Gmail connect only stores a
  read-only token.
- Live LinkedIn or X video publishing. The code now uses LinkedIn's versioned
  Videos/Posts APIs (MP4) and X's v2 chunked media flow (MP4/MOV), but no
  platform credentials are configured here, so those calls are **not measured**.
  Video processing can take up to five minutes and is reported on the post.
