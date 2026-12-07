# Phone Access Wizard Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Settings → Phone access becomes a one-click wizard: it installs Tailscale on Linux/Windows, walks the user through sign-in, publishes this install via Tailscale Serve, persists the public origin, and honestly shows "Not configured → … → Ready" until each step is detected complete.

**Architecture:** A new backend module `crates/api/src/phone_setup.rs` owns read-only probes (installed? signed in? published? which port?) and four action endpoints (install/login/publish/unpublish) mounted like the Updates routes. `GET /remote-access` gains a `steps` object; a live `public_origin` override on `AppState` makes publish/unpublish take effect without restart, with the value persisted to the YAML config file the loader already reads. The Settings card renders the checklist and polls status.

**Tech Stack:** Rust (axum, tokio process), existing `AppState`/`ApiError` patterns from `routes_updates.rs`, React + existing `useResource`/kit components, Tailscale CLI (`tailscale status --json`, `tailscale serve`).

**Spec:** `docs/superpowers/specs/2026-12-07-phone-access-wizard-design.md`

## Global Constraints

- Settings-only surface: no new nav items, no home/other page changes except `lib/page-help.ts` Settings copy if needed.
- Password first: publish is refused (409) until an app-lock password or API key exists — the server already refuses to boot exposed without auth (`crates/api/src/server.rs` `refuse_open_remote`); the wizard must never write an origin before that gate passes.
- Never `tailscale funnel`, never publish the backend port, never store Tailscale credentials.
- Honest states: every step is re-detected by probing the machine; a failed/absent probe yields "couldn't check", never a fabricated success.
- Every spawned command has a timeout; long-running install runs detached with a progress file (same pattern as Updates `apply`).
- No new dependencies. Parse `tailscale status --json`; fall back to text parsing only where JSON is unavailable.
- Notifications in v1 = permission prompt + honest state reporting only. No push delivery, and the UI copy must say delivery comes later.
- Repo rules: run the real tests after each task and show output; separate measured from assumed (Windows path is code-reviewed + command-construction-tested only, labelled not-exercised in TESTING.md).

## Review Focus

1. **Tailscale not installed** (fresh machine / CI): status must report `tailscaleInstalled:false` with all later steps false/unknown, HTTP 200 — never a 500 from a missing binary.
2. **Publish clicked before password is set**: must return 409 and write nothing (no config write, no `tailscale serve` call).
3. **`PLACE_ME_PUBLIC_ORIGIN` already set in env/.env**: env wins over the YAML file in the loader, so a file write would silently do nothing. Status must report `originSource:"environment"` and publish must not claim it persisted anything.
4. **`tailscale serve status` output shape varies by version** and the port it proxies may differ from `run.ports` after an update changed ports: step "published" requires BOTH serve active AND serve port == recorded frontend port; a mismatch fixture must parse to `published:false` with `servePort` reported.
5. **Sign-in abandoned mid-flow** (user closes the login tab): `tailscale up` child exits or hangs; status must eventually show `loginUrl:null` + not signed in, with no zombie process leak (detached child reaped/ignored, log file bounded).

## Amendments after design builder check (supersede conflicting task text)

The builder-check review of the spec found 9 blockers; verified in code by
the plan author. Apply these over the task text where they conflict:

- **Task 1:** `frontend_port()` chain = `run.ports` → `$PORT` env → `None`
  (never backend bind). `tailscale_bin()` resolution: state override →
  `PLACE_ME_TAILSCALE_BIN` → PATH → known Windows path
  `C:\Program Files\Tailscale\tailscale.exe`. Probe timeouts 5 s. `unknown`
  names fixed: `installed`, `status`, `serve`, `frontend_port`. Version OK
  but status failing ⇒ `unknown:["status"]`, installed stays true.
  `origin_source` ∈ `environment|config|wizard|none` (env var present ⇒
  environment; else boot config origin ⇒ config; else persisted ⇒ wizard).
  Resolve data dir via `config.resolve_data_dir()` (tests set config only).
- **Task 2:** Live-override readers are exhaustive: `routes.rs`
  remote_access, `middleware.rs:129/:207`, `hygiene.rs:105`,
  `app_lock.rs:200` cookie Secure (derive from effective origin). Add the
  `/auth/disable` guard (409 `auth_lock_required_for_public_origin` when
  effective origin exists and no API key) + HTTP test. `enabled` keeps its
  meaning: effective origin present.
- **Task 3:** Persistence = atomic `{data_dir}/public-origin.json`
  (`{"origin": "https://…"}` / cleared), loaded at boot in `server.rs`
  with_data_dir when boot origin is None; validated on load. NO YAML
  writes. Env-managed ⇒ apply live, write nothing, say so in message.
  Unpublish: `tailscale serve reset` → persist-clear → live-clear.
  Publish preflight: `GET /api/health` via the frontend port, else 409
  `phone_setup_frontend_unreachable`. Linux install: staged script +
  `pkexec` direct spawn awaited by a task writing the progress file (no
  systemd-run); pkexec missing/headless ⇒ 409 with manual commands in the
  message. Windows: pinned MSI URL (HEAD-verify at build), Authenticode
  signer check (`Get-AuthenticodeSignature`, subject contains Tailscale)
  before `Start-Process -Verb RunAs`. Login: detached to truncated
  `tailscale-login.log`, 202 now, URL via status polling. No env enable-gate
  (decision recorded in spec amendment 8).
- **Task 4:** Polling via explicit 3 s interval like the Updates page
  (initial fetch + interval, cleanup on unmount, stop when Ready) — do not
  use `useResource` polling (its contract forbids it). Ready badge = steps
  1–4 + origin. Step 5 copy: detection impossible server-side; notifications
  button copy says to open Settings on the phone to grant permission for
  that device. Unknown-names footnote humanised.
- **Task 5:** Restart round-trip uses the persisted file (restart backend,
  same data dir ⇒ origin still enabled). Serve off syntax verified against
  installed CLI (`serve reset`). Windows labelled not-exercised.

Everything else in the tasks stands.

## File Structure

- Create: `crates/api/src/phone_setup.rs` — probes, parsers, handlers, `routes()`.
- Modify: `crates/api/src/state.rs` — `tailscale_bin` test override + `public_origin` live override (`Option<Option<String>>`) with `public_origin()`/`set_public_origin()` accessors.
- Modify: `crates/api/src/lib.rs` — declare `phone_setup` module.
- Modify: `crates/api/src/router.rs` — merge `phone_setup::routes()` before the CORS layer (same placement rule as Updates/agents); add 4 entries to `ROUTES`.
- Modify: `crates/api/src/routes.rs` — `remote_access` extends its payload via `phone_setup::probe`.
- Modify: `crates/api/src/middleware.rs` — `host_is_trusted` and `is_safe_origin` read `state.public_origin()` instead of `state.config.public_origin_normalized()`.
- Modify: `crates/api/src/app_lock.rs` — cookie `Secure` derivation reads the effective origin, not boot config.
- Modify: `lib/api.ts` — `RemoteAccess` steps types + 4 action methods.
- Modify: `components/settings/security-panel.tsx` — `PhoneAccess` becomes the wizard checklist.
- Modify: `docs/REMOTE_ACCESS.md` — setup section rewritten to the wizard flow.
- Modify: `docs/TESTING.md` — measured results + honest gaps.
- Test: unit tests inside `phone_setup.rs`; HTTP tests appended to `crates/api/tests/http.rs`.

## Interfaces

Produced by Task 1 (used by all later tasks):

```rust
// crates/api/src/phone_setup.rs
pub struct PhoneSteps {           // serde camelCase
    pub password: bool,           // app-lock enabled OR api key configured
    pub tailscale_installed: bool,
    pub tailscale_signed_in: bool,
    pub serve_published: bool,
    pub frontend_port: Option<u16>,   // from {data_dir}/run.ports
    pub serve_port: Option<u16>,      // from `tailscale serve status`
    pub device_name: Option<String>,  // Self.DNSName sans trailing dot, sans suffix
    pub tailnet: Option<String>,      // MagicDNSSuffix
    pub origin_source: String,        // "config" | "environment" | "none"
    pub login_url: Option<String>,    // captured while sign-in pending
    pub unknown: Vec<String>,         // probe names that failed to answer
}
pub async fn probe(state: &AppState) -> PhoneSteps;
pub fn tailscale_bin(state: &AppState) -> PathBuf;
pub fn parse_status_json(raw: &str) -> Option<(String, String)>; // (dns_name, magic_suffix)
pub fn parse_serve_status(raw: &str) -> Option<u16>;             // published local port
pub fn parse_login_url(log: &str) -> Option<String>;
pub fn frontend_port(data_dir: Option<&Path>) -> Option<u16>;
```

Produced by Task 2 (used by Task 3 handlers + Task 4 UI):

```rust
// routes.rs RemoteAccess gains (additive, camelCase):
pub steps: phone_setup::PhoneSteps,
// state.rs:
impl AppState {
    pub fn public_origin(&self) -> Option<String>;       // override ?? config
    pub fn set_public_origin(&self, v: Option<String>);   // Some(None)=explicitly cleared
}
```

HTTP surface (all POST, 202 + `{started:true, runId, message}` like Updates apply):

- `POST /remote-access/install`
- `POST /remote-access/login`
- `POST /remote-access/publish`
- `POST /remote-access/unpublish`

Auth note (verified): none of these are in `is_public_path`, so `require_api_key` middleware gates them — loopback-only when no lock/key, session cookie required once a lock exists. That is the desired behaviour; **do not** add exemptions.

---

### Task 1: Probes and parsers (`phone_setup.rs`, no routes yet)

**Files:**
- Create: `crates/api/src/phone_setup.rs`
- Modify: `crates/api/src/state.rs` (`tailscale_bin: Option<PathBuf>` field, default `None` in `new()`)
- Modify: `crates/api/src/lib.rs` (module declaration)

**Interfaces:**
- Consumes: `AppState { config, data_dir }`, `app_lock::is_enabled(state)`.
- Produces: `PhoneSteps`, `probe`, `tailscale_bin`, the four parsers, `frontend_port` (signatures above).

- [ ] **Step 1: Write failing unit tests** for the parsers with captured real output shapes:
  - `parse_status_json` on a real `tailscale status --json` fixture (trimmed): `Self.DNSName="sunny-hp-250-g8-notebook-pc.tailfc8342.ts.net."`, `MagicDNSSuffix="tailfc8342.ts.net"` → `Some(("sunny-hp-250-g8-notebook-pc.tailfc8342.ts.net", "tailfc8342.ts.net"))` (trailing dot stripped). Logged-out/garbage input → `None`.
  - `parse_serve_status` on real output `https://…ts.net (tailnet only)\n|-- / proxy http://127.0.0.1:3000` → `Some(3000)`; on `No serve config` → `None`; on a wrong-port fixture (proxy `127.0.0.1:3100`) → `Some(3100)` (Review Focus #4: parser reports, `probe` decides).
  - `parse_login_url` on a log tail containing `To authenticate, visit:\n\n\thttps://login.tailscale.com/a/…` → that URL; absent → `None`.
  - `frontend_port` reads `FRONTEND_PORT=3000` from a temp `run.ports`; missing file/malformed line → `None`.
- [ ] **Step 2: Run tests, verify they fail** (`cargo test -p place-me-api phone_setup` — compile errors expected).
- [ ] **Step 3: Implement** the module:
  - `tailscale_bin`: `state.tailscale_bin` → env `PLACE_ME_TAILSCALE_BIN` → `PathBuf::from("tailscale")`.
  - `probe`: run `tailscale version` (installed = exit ok); `tailscale status --json` (signed-in + dns/suffix via parser); `tailscale serve status` (serve_port via parser); `serve_published = serve_port.is_some() && frontend_port.is_some() && serve_port == frontend_port` — if frontend port unknown but serve active, `serve_published=false` and add `"frontend_port"` to `unknown`. Any command error/timeout (3 s each) → push probe name (`"installed"`, `"status"`, `"serve"`) to `unknown`, field stays false/`None`.
  - `password = app_lock::is_enabled(state) || api_key configured/non-empty` (same test as `remote_access` today).
  - `origin_source`: `"environment"` if `PLACE_ME_PUBLIC_ORIGIN` is set in env (non-empty), else `"config"` if `state.public_origin()` is Some, else `"none"`. (Uses the Task-2 accessor; until Task 2 lands, read `state.config.public_origin` and note the one-line swap.)
  - `login_url`: only when installed && !signed_in: tail `{data_dir}/tailscale-login.log` (last 8 KB) through `parse_login_url`; no data dir → `None`.
  - All command runs via a small `run_capture(bin, args, timeout)` helper returning `Result<String, String>`; never shell strings — argv only.
- [ ] **Step 4: Run tests, verify pass**; run `cargo clippy -p place-me-api --all-targets -- -D warnings` and `cargo fmt --check`.
- [ ] **Step 5: Commit** — `feat(api): phone-setup probes (tailscale installed/signed-in/published/port)`.

### Task 2: Live origin override + extended status endpoint

**Files:**
- Modify: `crates/api/src/state.rs` (override field + accessors)
- Modify: `crates/api/src/routes.rs:1426-1455` (`RemoteAccess` + `remote_access`)
- Modify: `crates/api/src/middleware.rs` (two readers), `crates/api/src/app_lock.rs` (cookie-secure reader — find via `cookie_secure_resolved` call sites and route through `state.public_origin()`)
- Test: `crates/api/tests/http.rs` (append)

**Interfaces:**
- Consumes: Task 1 `probe`/`PhoneSteps`.
- Produces: `AppState::public_origin()/set_public_origin()`, extended `GET /remote-access` JSON:
  `{enabled, publicOrigin, authenticatedRequired, steps:{…}}` where `enabled`/`publicOrigin` now read the override.

- [ ] **Step 1: Write failing HTTP tests**:
  - `remote_access_reports_steps_not_configured_without_tailscale`: app with temp data dir, no tailscale on PATH injection (`state.tailscale_bin = Some("/nonexistent/tailscale")`, no lock) → 200, `steps.tailscaleInstalled==false`, `steps.password==false`, `steps.unknown` contains `"installed"`, legacy fields unchanged (`enabled:false, publicOrigin:null, authenticatedRequired:false`). (Review Focus #1.)
  - `remote_access_reflects_live_origin_override`: after `state.set_public_origin(Some("https://pc.example.ts.net"))`, GET shows `enabled:true, publicOrigin:"https://pc.example.ts.net"` without restart; after `set_public_origin(None)` (cleared) → `enabled:false`.
- [ ] **Step 2: Run, verify fail.**
- [ ] **Step 3: Implement**:
  - `state.rs`: `pub public_origin_override: Arc<RwLock<Option<Option<String>>>>` default `None`; `public_origin()` = override flattened ?? `config.public_origin`; `set_public_origin(v)` stores `Some(v)`.
  - `middleware.rs`: replace the two `state.config.public_origin_normalized()` calls with a helper that normalizes `state.public_origin()` the same way `Config::public_origin_normalized` does (extract/reuse `normalize_origin`).
  - `app_lock.rs`: wherever `cookie_secure_resolved()` is consulted for session cookies, effective scheme comes from `state.public_origin()` (`https://` → Secure) — keep the Config method test green by delegating: if override present, derive from it.
  - `routes.rs`: `RemoteAccess` gains `steps: PhoneSteps`; fill from `phone_setup::probe(&state).await`; `enabled`/`public_origin` from `state.public_origin()`.
- [ ] **Step 4: Run** `cargo test -p place-me-api` (full crate) + clippy + fmt; existing middleware/app_lock tests must pass unchanged except where the reader moved.
- [ ] **Step 5: Commit** — `feat(api): live public-origin override + steps in /remote-access`.

### Task 3: Action endpoints (install / login / publish / unpublish)

**Files:**
- Modify: `crates/api/src/phone_setup.rs` (handlers + `routes()` + persistence helpers)
- Modify: `crates/api/src/router.rs` (merge before `.layer(cors_layer…)`, add 4 `ROUTES` entries)
- Test: `crates/api/tests/http.rs`, unit tests in `phone_setup.rs`

**Interfaces:**
- Consumes: Tasks 1–2 (`probe`, `state.public_origin/set_public_origin`, `AppState.data_dir` via `with_data_dir` in tests).
- Produces: the four POST endpoints; `persist_public_origin(state, Option<&str>) -> Result<PersistOutcome, String>` with `PersistOutcome::{Written(PathBuf), EnvManaged, Cleared}`; progress file `{data_dir}/phone-setup-progress.json` (`{runId,state,phase,message,error}`) for install.

- [ ] **Step 1: Write failing tests**:
  - Unit: `install_command` construction — Linux argv contains `pkexec`, script path, and the script body contains `signed-by=` and `apt-get install -y tailscale`; Windows argv contains `powershell.exe`, `-Verb RunAs`, and the pinned MSI URL (builder confirms the current `pkgs.tailscale.com` stable MSI URL with a HEAD request at build time and pins it with a comment). Other-OS → held in `#[cfg]` branches; test asserts the Linux/Windows constructors only.
  - Unit: `persist_public_origin` against a temp YAML file: writes `public_origin: https://…` preserving an existing unrelated key; clearing removes the key; atomic (no `.tmp` left behind); env-set case returns `EnvManaged` and writes nothing. (Review Focus #3.)
  - HTTP: `publish_before_password_is_refused`: fake tailscale (script on `state.tailscale_bin`) reporting installed+signed-in, no lock/key → POST publish = 409, code `phone_setup_password_required`; config file unchanged; fake's serve never invoked (marker file absent). (Review Focus #2.)
  - HTTP: `publish_happy_path_persists_and_applies`: lock enabled (or api key) + fake tailscale whose `status --json` returns DNS `pc.tailnet.ts.net.` and `serve --bg` records its target port → POST publish = 200; response `publicOrigin=="https://pc.tailnet.ts.net"`; temp config file contains it; subsequent GET /remote-access shows `enabled:true` (live override works). Fake `serve status` must then report the same port as `run.ports` → `steps.servePublished==true`.
  - HTTP: `install_when_already_installed_is_noop`: fake `tailscale version` exits 0 → POST install = 202 with message containing `already installed`; no progress file with failure.
  - HTTP: `login_captures_url`: fake `tailscale up` prints the authenticate URL to stdout and exits; after POST login, GET status (not signed in) has `steps.loginUrl` set; marker proves stdout landed in `{data_dir}/tailscale-login.log`. (Review Focus #5: also assert the log file is truncated on each login call.)
- [ ] **Step 2: Run, verify fail.**
- [ ] **Step 3: Implement**:
  - `routes()`: four POST routes; merge in `router.rs` next to `routes_updates::routes()` (before CORS). Add `("POST","/remote-access/install")` etc. to `ROUTES`.
  - Shared guard for publish: installed? signed-in? password? — each miss is a 409 with a distinct `code` (`phone_setup_not_installed`, `phone_setup_not_signed_in`, `phone_setup_password_required`) and a human message the UI shows verbatim.
  - `install`: if probe says installed → 202 already-installed noop. Else write `{data_dir}/phone-setup-install.sh` (Linux; exact apt flow proven in this session: noarmor keyring file + `deb [signed-by=…]` line + `apt-get update` + noninteractive install + `systemctl enable --now tailscaled`; chmod 755 via metadata) → seed progress file (`phase:"installing"`) → spawn detached like Updates `apply` (Linux: `pkexec bash <script>`; if `systemd-run` present wrap the pkexec?? No — pkexec needs the graphical session; spawn `pkexec` directly as a child with stdout/stderr to `{data_dir}/phone-setup.log`; Windows: PowerShell `-Command` downloading the pinned MSI to data dir then `Start-Process msiexec -Verb RunAs -Wait` equivalent, all inside the spawned PowerShell). Return 202 `{runId}`. Unsupported OS → 501 with doc pointer. **On Linux the script writes progress phases itself? No** — keep it simple per spec: the server only seeds `starting`; completion is detected by the next status probe (`tailscaleInstalled` flips true). Progress file records final `done`/`failed` only if the child is awaited in a spawned task — implement a `tokio::spawn` that awaits the child and rewrites the progress file; harmless if the server restarts meanwhile (status probe is the truth).
  - `login`: truncate `{data_dir}/tailscale-login.log`; spawn detached `{bin} up` with stdout/stderr → that file, stdin null (on Windows the same argv via the resolved `.exe` path from `where tailscale`; builder handles PATH resolution — probe failures already degrade honestly). Return 202. If already signed in → 202 `already signed in`.
  - `publish`: guards → `serve --bg --https=443 http://127.0.0.1:{frontend_port}` (30 s timeout; missing run.ports → use the probed/default 3000 and note it in the response message) → re-probe for DNS name → origin = `https://{dns}` → `validate_public_origin` → `persist_public_origin` → `set_public_origin(Some(origin))` → 200 with fresh status payload. `EnvManaged` outcome → still apply live + message notes the env var is authoritative.
  - `unpublish`: `serve --https=443 off` (ignore failure if already off) → persist cleared (or `EnvManaged` note) → `set_public_origin(None)` → 200 fresh status.
- [ ] **Step 4: Run** crate tests + clippy + fmt; full `cargo test --workspace` count recorded.
- [ ] **Step 5: Commit** — `feat(api): phone setup actions (install/login/publish/unpublish)`.

### Task 4: Settings wizard UI

**Files:**
- Modify: `lib/api.ts` (`RemoteAccess` steps type + `installPhoneAccess`, `loginPhoneAccess`, `publishPhoneAccess`, `unpublishPhoneAccess`)
- Modify: `components/settings/security-panel.tsx` (`PhoneAccess` → checklist wizard; keep panel placement and copy-button behaviour)
- Modify: `lib/page-help.ts` (Settings entry: mention the wizard only if wording needs it — builder checks current copy)

**Interfaces:**
- Consumes: Task 2 payload, Task 3 endpoints (all return `{started, runId, message}` or status JSON — UI treats errors via existing `describeError`).
- Produces: the visible wizard; no new routes/pages.

- [ ] **Step 1: Types first** — extend `RemoteAccess`:
  ```ts
  export type PhoneSteps = { password: boolean; tailscaleInstalled: boolean; tailscaleSignedIn: boolean; servePublished: boolean; frontendPort: number | null; servePort: number | null; deviceName: string | null; tailnet: string | null; originSource: "config"|"environment"|"none"; loginUrl: string | null; unknown: string[] };
  export type RemoteAccess = { enabled: boolean; publicOrigin: string | null; authenticatedRequired: boolean; steps: PhoneSteps };
  ```
  Add the four methods next to `remoteAccess`.
- [ ] **Step 2: Rewrite `PhoneAccess`** as the checklist (keep the `enabled` prop for the warning copy):
  - Badge: `Not configured` (no step beyond password done) / `Setting up…` (some done, not published) / `Ready` (published + origin). Exact strings from spec.
  - Rows (state icon ✓/○ + label + one-line why + action when incomplete):
    1. *App-lock password* — done when `steps.password`; action scrolls/focuses the password form above (anchor `#settings-security` password inputs) — label "Set password above".
    2. *Tailscale on this computer* — [Install]: note "your computer will ask permission"; busy state while progress unknown; error verbatim from API.
    3. *Sign in to Tailscale* — [Sign in]: opens `steps.loginUrl` in a new tab when present (poll creates it); copy: "free account, stays yours — Place Me never sees the password".
    4. *Publish this install* — [Publish] (disabled until steps 1–3 true, with why-text): one click; on success row 5 appears.
    5. *On your phone* — origin code block + Copy (existing behaviour) + steps: install Tailscale app, same account, VPN on, open URL, *Add to Home Screen / Install app*; plus **Ask for notifications** button → `Notification.requestPermission()` guarded by `'Notification' in window`, result line ("Notifications allowed on this device — message delivery arrives in a later version." / denied / unsupported), never stored server-side.
  - When `steps.unknown` non-empty: footnote "Couldn't check: <names> — is Tailscale running?".
  - When `originSource==="environment"`: footnote "Address is managed by PLACE_ME_PUBLIC_ORIGIN in your environment."
  - [Turn off phone access] quiet button when published → `window.confirm` (existing panel pattern) → unpublish.
  - Poll `remoteAccess()` every 3 s while not Ready and the panel is mounted (cleanup on unmount); stop polling when Ready. Reuse `useResource` reload timer pattern from `app/updates/page.tsx` if simpler — builder's choice, one mechanism only.
- [ ] **Step 3: Verify** — `npm run typecheck`, `npx eslint` on touched files, `npm run build` (no-mock gate), then browser smoke against a fresh stack (template in TESTING.md): 108 pages, 0 problems.
- [ ] **Step 4: Commit** — `feat(settings): phone access setup wizard (install/sign-in/publish checklist)`.

### Task 5: Docs + live verification

**Files:**
- Modify: `docs/REMOTE_ACCESS.md` (setup steps 1–7 → wizard flow; keep security model, lost-phone, troubleshooting; fix the troubleshooting row that references `place-me remote status`)
- Modify: `docs/TESTING.md` (results table + honest gaps)

- [ ] **Step 1: Manual live pass on this machine** (real binaries, fake only where noted):
  - PATH-shadow probe check: with `PLACE_ME_TAILSCALE_BIN` unset vs a failing fake, Settings shows the matching honest state (screenshots not required — record the status JSON).
  - Real round-trip: current install is already published+passworded. POST unpublish → status `servePublished:false, enabled:false`; POST publish → back to Ready with the same `https://sunny-hp-250-g8-notebook-pc.tailfc8342.ts.net`; config file contains the origin; restart backend (`./run.sh` relaunch) → GET /remote-access still `enabled:true` (persistence proven, not assumed).
  - Phone pass over `ts.net` with the USB tunnel removed (`adb reverse --list` empty): unlock screen → password → home loads; wizard card shows Ready. (Text dumps only — no screenshots into the model.)
  - Windows: record "not exercised here" with the command-construction tests as the measured part.
- [ ] **Step 2: Full gates** — `cargo test --workspace`, clippy `-D warnings`, `cargo fmt --check`, `npm run typecheck`, `npm run build`, smoke 108/0.
- [ ] **Step 3: Update docs** per the measured results; commit docs separately.
- [ ] **Step 4: Commit** — `docs: phone access wizard setup + measured verification`.

## Self-Review (plan vs spec)

- Spec coverage: steps checklist → Tasks 2/4; auto-install Linux+Windows → Task 3; minimal questions (detect hostname/tailnet/ports) → Task 1 probes; live+persistent origin → Tasks 2–3; "Not configured" honesty → Tasks 1/2/4 unknown handling; notifications permission-only → Task 4 row 5; Settings-only → no nav changes anywhere; UNPUBLISH off-ramp → Task 3; docs rewrite → Task 5. No gaps found.
- Step scan: every step names an exact file/signature/expected output; the two builder's-choice points (poll mechanism in Task 4; MSI URL pin at build time in Task 3) are bounded choices with verification, not open questions.
- Type consistency: `PhoneSteps` field names match between Task 1 Rust struct and Task 4 TS type; endpoint codes (`phone_setup_*`) used in Task 3 only; `originSource` values (`config|environment|none`) identical in both.
- Review Focus mapping: #1 → Task 2 test 1; #2 → Task 3 HTTP test; #3 → Task 3 persist unit test + `originSource`; #4 → Task 1 parser/probe tests; #5 → Task 3 login test.
- Proportion: 5 tasks for a 198-line spec — the backend/frontend split is inherent (probes ≠ actions ≠ UI), not transcript padding.
- Pending: builder-check review of the spec was still running when this plan was written; reconcile its findings into this plan before execution starts.

- **Task 3+ (post-review, measured live):** serve writes need the user to
  be a tailscale operator. Add probe field `operator` (parse
  `tailscale debug prefs` Operator list — builder confirms shape live),
  a 409 `phone_setup_not_operator` guard on publish/unpublish when
  unauthorized, and an `allow-operator` action spawning
  `pkexec tailscale set --operator=<current user>` (Windows: elevated
  PowerShell equivalent). UI step 4 shows the grant button when needed.
