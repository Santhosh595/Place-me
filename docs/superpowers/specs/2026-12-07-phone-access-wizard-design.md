# Design — Settings → Phone Access one-click setup (2026-12-07)

## Intent and why

Place Me's phone access (Tailscale Serve → PWA on the phone) works today, but
getting there took a dozen manual terminal steps: install Tailscale via apt,
fix the keyring/repo, `tailscale up`, set the app-lock password, add
`PLACE_ME_PUBLIC_ORIGIN` to `.env`, restart, enable Serve in a browser, run
`tailscale serve`. The owner is about to open-source the project; a feature
that only the author can set up is a liability in a viva and in the wild.

This feature turns that into a Settings wizard: the user presses **Enable**,
the app installs/configures what it can, and asks only for what only a human
can do (approve the OS installer prompt, sign into their own Tailscale
account, install the phone app, grant browser notifications). Until setup is
complete the card honestly says **Not configured** with the exact next step.

Scope guard (owner's words): this is an *extra feature inside Settings only* —
nothing in the main nav, home, or any other surface.

## Goals

- Settings → Phone access shows a true step checklist, each step lit only
  when detected on this machine: **1 Password → 2 Tailscale installed →
  3 Signed in → 4 Published (Serve) → 5 Ready on the phone**.
- **Enable** performs every automatable step on Linux and Windows:
  install Tailscale (native OS prompts for elevation), open the sign-in page,
  publish this install's frontend port via `tailscale serve`, persist the
  public origin so it survives restart, and copy the phone URL.
- Minimal questions: the wizard never asks for anything it can detect
  (hostname, tailnet name, ports, serve state are all read from the machine).
- Honest states everywhere: "Not configured", "Waiting for sign-in…",
  "Install failed: <reason>" — never a fake green check.
- Notifications: after the phone app is installed, the wizard asks for browser
  notification permission and reports granted/denied/default. Real push
  delivery is explicitly out of scope and the UI says so.

## Non-goals / anti-goals

- No Funnel, no port-forwarding, no exposing the backend port directly.
- No Tailscale account creation, no storing Tailscale credentials/keys.
- No changes to the main navigation or any non-Settings surface.
- Anti-goal: a wizard that claims success while nothing is actually
  configured. Every claim must be re-detectable by a fresh status call.

## Constraints (measured in this repo)

- `GET /remote-access` already returns `{enabled, publicOrigin,
  authenticatedRequired}` (`crates/api/src/routes.rs:1441`). The wizard
  extends this payload; the existing Settings card keeps working.
- `public_origin` is boot-time config (`Config`, `crates/core/src/config.rs`);
  changing it today requires editing `.env`/`config.yaml` and restarting.
  The wizard must make it live-editable **and** persistent, or "Enable" is a
  lie. Persistence: write to the existing layered config file
  (`config.yaml` in the cwd when present, else the data-dir copy the loader
  already checks — loader order verified in `config.rs:533`) — never to
  `.env` from the server (the server must not rewrite user shell config).
  Exact file chosen at plan time per loader order; the test asserts a
  restarted server reads the same origin back.
- The server refuses to start with a public origin but no app-lock password
  or API key. The wizard must therefore require the password step *before*
  writing any origin.
- Frontend port: `run.sh` records `BACKEND_PORT`/`FRONTEND_PORT` in
  `${DATA_DIR}/run.ports` (`run.sh:127`). The publish step reads that file;
  if absent it falls back to the config bind/`3000` default and the UI says
  which port it will publish.
- Elevation: Linux `pkexec` (graphical dialog) or the staged-script fallback
  documented in `docs/REMOTE_ACCESS.md`; Windows: `Start-Process -Verb RunAs`
  for the official MSI. The app *triggers* the prompt; the user approves.
  No sudo password is ever collected by the app itself.
- Installing from a server process that dies on restart: install/login/
  publish steps run as detached children (same pattern as the update flow's
  `systemd-run --user` / detached spawn in `routes_updates.rs`); status is
  always re-detected, never trusted from memory.
- Tailscale CLI output is parsed defensively (status JSON via
  `tailscale status --json` where available; plain-text fallback). Every
  probe has a timeout; probe failure = honest "unknown", never a crash.

## Amendments after builder check (2026-12-07 — supersede conflicting text above)

A builder-check review verified every line reference but found 9 blockers in
what the draft concluded. Resolutions, all checked in code:

1. **Persistence target.** There is no data-dir `config.yaml` fallback in the
   loader (`config.rs:531-534`); env always wins over the YAML file. So the
   wizard persists the origin to a dedicated atomic file
   `{data_dir}/public-origin.json`, loaded at boot (`server.rs` with_data_dir
   path) only when boot config has no origin. Precedence: env/config file >
   wizard file. `originSource` ∈ `environment|config|wizard|none`. If env
   manages the origin, publish applies live and says so, writing nothing.
   No YAML dialect traps, no cwd dependence, no secret reserialisation.
2. **Live apply.** `AppState` override (not `Config` surgery). Every reader
   routes through it: `routes.rs` remote_access, `middleware.rs` Host trust
   (:129) and CSRF allowlist (:207), `hygiene.rs:105` HSTS, `app_lock.rs:200`
   cookie `Secure`. Consequences stated: live-enable flips `Secure` on for
   new cookies; live-clear 403s browsers on the ts.net origin at once.
   Unpublish order: serve off → persisted clear → live clear.
3. **Auth model.** Wizard step 1 is "Authentication" = app-lock password
   **or** API key (mirrors boot refusal, `server.rs:134`). New POSTs are
   NOT added to `is_public_path`; they inherit middleware gating (session/
   key, else loopback-only). Install/login reachable loopback pre-password
   is intentional; publish/unpublish additionally require authentication
   configured (409). `/auth/disable` gains a guard: 409 when an effective
   public origin exists and no API key remains.
4. **Frontend port.** Chain: `{data_dir}/run.ports` → `$PORT` env → unknown.
   Never the backend bind port. Unknown port → publish refused with
   instructions. Publish preflights `GET http://127.0.0.1:<port>/api/health`.
   Windows has no `run.ports` (run.ps1), so `$PORT`/unknown is its path.
5. **Login mechanism.** Detached `tailscale up`, stdout/stderr to
   `{data_dir}/tailscale-login.log` (truncated per attempt), 202 returned
   immediately; status polling surfaces `loginUrl` parsed from the log tail.
6. **Linux install.** Staged script in the data dir (signed-by keyring flow
   proven this session), run via `pkexec` directly (not `systemd-run` —
   that grants no root). Awaiting spawn task writes the progress file;
   headless/agent-less failure surfaces the manual commands in the UI.
7. **Windows install.** Pinned official MSI URL (HEAD-verified at build
   time), Authenticode signer check before elevated install, and
   `tailscale_bin()` resolution: override → env → PATH → known
   `C:\Program Files\Tailscale\tailscale.exe` (server PATH is stale
   post-install).
8. **Enable-gate decision (our call, owner may overturn):** no env opt-in
   gate like self-update. Middleware already restricts these endpoints to
   session/API-key or loopback; installs use OS-signed packages; publish
   requires the authentication step. UI confirmations for publish/unpublish.
9. **Ready rule.** Ready = steps 1–4 true (endpoint detected). Step 5 is
   guidance only — no server probe can see the phone. Notification
   permission is per-browser: copy tells the user to open Settings **on the
   phone** to grant it for that device; state stays local to that browser.

Minors folded in: probe timeouts 5 s (publish 30 s); `unknown` names defined
(`installed|status|serve|frontend_port`, daemon-down ⇒ `status` unknown with
installed true); `ROUTES` + client helpers; routes stay before the CORS
layer; UI polling follows the Updates-page interval precedent (not
`useResource`, whose contract forbids polling); `enabled` keeps its meaning
(effective origin present); unpublish uses `tailscale serve reset`
(verified against CLI 1.106 help); all failures use the standard `ApiError`
envelope with stable codes; Windows/PATH-shadow verification labelled
measured-vs-assumed.

## Approaches considered

**A — Wizard module in the backend (chosen).** New `phone_setup` routines in
`crates/api` (probes + actions), `remote-access` payload extended with
per-step state, Settings card becomes the checklist wizard. *Trade-off:* most
code, but every step is detectable, testable, and identical in logic across
OSes (only install/login command construction differs per platform).

**B — Installer scripts behind buttons (rejected).** `setup-phone.ps1`/`.sh`
did the work; UI polled a status file. Rejected: failures become opaque
script exits, Linux/Windows logic drifts, and the UI cannot say *which* step
failed — defeating the honesty requirement.

**C — Better manual checklist only (rejected).** Instructions + copy buttons,
no automation. Rejected: fails the owner's core requirement ("click Enable,
it downloads everything, ask only what's needed").

## The design (approach A)

### Backend — `crates/api/src/phone_setup.rs` (new, small)

Probes (all timeout-bounded, all read-only):
- `tailscale_installed`: `tailscale version` succeeds.
- `tailscale_signed_in` + identity: `tailscale status --json` → own DNS name
  (`example-pc.tailXXXX.ts.net`) and peer list.
- `serve_active` + published port: `tailscale serve status` output contains
  this machine's name and the expected frontend port.
- `frontend_port`: from `${data_dir}/run.ports` if present, else start from
  config defaults and mark the UI copy "publishing port N".

Actions (explicit POSTs, only from Settings; each returns immediately with
202 + a run id, mirroring the Updates apply pattern):
- `POST /remote-access/install` — Linux: apt repo/keyring (`signed-by`)
  + `apt-get install tailscale` + `systemctl enable --now tailscaled` via a
  staged script run under `pkexec`; Windows: download official MSI to the
  data dir and launch elevated (`Start-Process -Verb RunAs`), user approves
  UAC. If already installed → no-op success ("already installed").
- `POST /remote-access/login` — runs `tailscale up`, captures the
  `https://login.tailscale.com/…` URL from its output, returns it; the UI
  opens it. Polling status detects "Success."
- `POST /remote-access/publish` — requires password step done; runs
  `tailscale serve --bg --https=443 http://127.0.0.1:<frontend_port>`,
  derives `https://<dnsname>` from status JSON, persists it as the public
  origin (config file, atomic write), and applies it live to
  `state.config` (needs `Arc<Config>` → interior mutability for this one
  field, or a config reload hook — builder's call, tested either way).
- `POST /remote-access/unpublish` — `tailscale serve --https=443 off`,
  clears the persisted origin. (Symmetric off-ramp; cheap insurance.)

Status payload (extends `RemoteAccess`, additive fields only):
```json
{
  "enabled": true, "publicOrigin": "https://…", "authenticatedRequired": true,
  "steps": {
    "password": true,
    "tailscaleInstalled": true,
    "tailscaleSignedIn": true,
    "servePublished": true,
    "frontendPort": 3000,
    "deviceName": "example-pc", "tailnet": "tailXXXX.ts.net"
  }
}
```
Unknown probe → that step is `false` with an added `stepsUnknown: [...]`
note; UI shows "couldn't check" rather than a red X.

### Frontend — Settings card wizard (`components/settings/security-panel.tsx`)

Replaces the passive `PhoneAccess` block (same panel, same place):
- Header badge: **Not configured** / **In progress** / **Ready** from steps.
- Checklist rows with state icon + one-line why (e.g. "Set an app-lock
  password first — the server refuses a public address without one").
- Per-step action button only when that step is next/needed:
  *Password* → focuses the existing password form above ·
  *Install on this computer* → Enable install (explains the OS prompt is
  coming) · *Sign in* → opens the Tailscale page · *Publish* → one click ·
  *On your phone* → copy URL + "install Tailscale on the phone, keep its VPN
  on" + **Ask for notifications** button (Notification.requestPermission)
  with honest copy: "asks permission now; message delivery arrives in a
  later version".
- Polls `/remote-access` every few seconds while any step is actionable;
  stops when Ready or when the user closes Settings.
- Destructive actions (unpublish) behind the existing `window.confirm`
  pattern already used in this panel.

### Docs

- Rewrite the setup section of `docs/REMOTE_ACCESS.md` to the wizard flow
  (the current text references the nonexistent `place-me remote on`).
- Add a phone-setup section to `lib/page-help.ts` Settings entry only if the
  card changes what Settings does (builder check).

## What's left to the builder

- Exact config file + live-apply mechanism for `public_origin` (see
  Constraints) — must round-trip through a restart in a test.
- PowerShell elevation/detach incantation on Windows (untestable here;
  code-reviewed + `cargo test` for command construction only, labelled as
  such in TESTING.md).
- Whether install/login/publish share one run-id/progress file (like
  Updates) or just poll status — polling is the smaller design; pick that
  unless implementation proves otherwise.
- Error strings: every failure path returns a human reason the UI shows
  verbatim ("apt could not reach pkgs.tailscale.com") — wire them through
  `describeError` like the rest of Settings.

## Verification plan (matches repo rules)

- Rust: unit tests for command construction + status parsing (fixtures);
  HTTP tests for the four endpoints incl. "publish before password → 409",
  "install when present → already-installed no-op", "status steps reflect a
  fake tailscale on PATH".
- Live on this machine: full walk with Tailscale temporarily "uninstalled"
  only at the probe level (PATH-shadowed fake) — never actually removing the
  real install; real publish/unpublish round-trip; phone loads over
  `ts.net` with USB tunnel removed.
- Frontend: typecheck + build + browser smoke (108 pages) + manual phone
  pass for the wizard card.
- Windows path: labelled "not exercised here" in TESTING.md, like the
  `update.sh` entry — no fake claims.


10. **Operator prerequisite (measured live).** `tailscale serve` writes as
    the calling user fail with `Access denied` until the user is a
    tailscale operator (`tailscale set --operator=$USER`, needs one
    elevation). The wizard must detect this (serve probe failure +
    `tailscale debug prefs` Operator check) and surface a one-click
    "Allow this user to publish" action instead of a raw CLI error.
    Measured 2026-12-07: unpublish silently no-opped pre-grant; publish
    round-trip works post-grant.
