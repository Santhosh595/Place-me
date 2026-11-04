# Private browser

**Status:** implemented, local only. The reader signs in to LinkedIn or X in a
visible browser. The Copilot can read that page and propose changes; every
change needs the reader's approval. No live LinkedIn or X session, post, or
application has been exercised in this environment because no account credentials
are configured.

This is deliberately separate from **Browser apply** (`/browser`). That feature
fills ATS application forms and has its own session vault, allowlist and submit
checks. The private browser is for the reader's own LinkedIn or X account and
has a narrower allowlist and a different approval path.

## The workflow

1. Open **Private browser** (`/private-browser`).
2. Pick LinkedIn or X and click **Connect**. A visible Chrome window opens at
   the site's sign-in page. Sign in there; the app never receives the password.
3. Click **Save session**. The Playwright `storageState` is encrypted and saved
   under the private key for that site.
4. Open a run. A second visible window opens at the saved session. The page
   shows a screenshot, the live title and URL, and the audit tail.
5. Agent access is **off** by default. Turn it on when the Copilot should be
   able to read the page. Turning it off also clears a pending action.
6. In Copilot, the `private_browser` tool can `status`, `open`, `read`,
   `navigate`, `click`, `type`, `press`, `scroll` and `close`. The tool call is
   a proposal; once approved, the executor approves the one queued page action.
   A second change needs another tool call and another approval.
7. The page also shows any pending action with **Approve** and **Reject**, so a
   reader who is watching can approve without returning to Copilot.

A run expires after 30 minutes. At most two private runs are open at once; the
oldest is closed when a third is requested.

## Security model

- **Separate sessions.** Private sessions use the vault keys `private-linkedin`
  and `private-x`. The ATS sessions (`greenhouse`, `lever`, `ashby`, `workday`)
  are not readable from this feature.
- **Narrow allowlist.** Only `linkedin.com` / `www.linkedin.com` and `x.com` /
  `www.x.com` / `twitter.com` / `www.twitter.com` are accepted. Every top-level
  navigation is re-checked, including redirects. Non-HTTPS URLs and URLs with
  embedded credentials are refused.
- **No arbitrary browsing.** The worker rejects any run or navigation outside
  the selected site. A popup that leaves the allowlist is closed.
- **Agent access is a second switch.** A saved session is not enough. A run
  opened from the page starts with `agentAccess: false`, and every read or
  change is refused until the reader turns it on. The Copilot's `open` call
  sets it on only after the reader approves that tool call. Turning it off
  clears the pending action.
- **Mutating actions wait.** `navigate`, `click`, `type`, `press` and `scroll`
  create a pending action with a reason. Nothing runs until an explicit
  approval. The action is claimed before execution, so two approvals cannot
  run it twice.
- **Credential-shaped typing is refused.** The worker will not type into
  password, hidden, file, one-time-code, payment, token, or similarly named
  fields. The tool description also tells the model never to type a credential.
- **Bounded actions.** Text, selectors, keys and reasons have length limits.
  Scroll amounts are bounded. The run count and lifetime are bounded.
- **Local transport.** The worker binds `127.0.0.1` on an ephemeral port,
  requires a random per-process token, and uses request and header timeouts.
- **Encrypted at rest.** Session state is sealed with AES-256-GCM by the same
  vault used by Browser apply. The key comes from the OS keyring when available;
  otherwise a `0600` key file beside the vault is used and the page reports the
  weaker fallback.
- **Screenshots and audit.** Screenshots are `0600` under the data directory and
  are served only through the authenticated API. The audit log records the site,
  run, action and reason, never typed values. Page text and screenshots can
  contain personal data; treat the data directory as sensitive.
- **External consent.** Copilot refuses `private_browser` when external consent
  is off, even if the active model is local. The private page itself still works
  locally without Copilot.

## What it does not do

- It does not sign in for the reader, solve CAPTCHAs, or bypass a challenge.
- It does not post, apply, comment or message on its own. A model can propose a
  click or a typed value; the reader approves that one action.
- It does not read cookies, passwords or browser profile files. It uses the
  Playwright `storageState` the reader chose to save.
- It does not guarantee that a site's terms allow automation. Use the reader's
  own account and follow the site's rules.
- It does not keep a browser window open after 30 minutes or after the worker
  shuts down.

## Measured

```text
node --test browser/worker.test.mjs browser/private.test.mjs
  4 passed; 0 failed
cargo test -p career-os-api --lib routes_private_browser::tests
  3 passed; 0 failed
```

The worker test covers handshake, token refusal, private status, and the refusal
to open a run without a saved session. The Rust tests cover host allowlists, run
id shape, and mutating-action validation.

## Not measured

- A real LinkedIn or X sign-in, saved session, page read, or action.
- A live Copilot run that calls `private_browser`.
- Whether a site's current DOM exposes the controls the model expects.
- CAPTCHA, two-factor, or anti-automation challenges.

## Component map

| piece | file |
|---|---|
| Private site allowlist and action validation | `browser/private.mjs` |
| Worker endpoints and run lifecycle | `browser/worker.mjs` |
| Encrypted session vault | `browser/vault.mjs` |
| Rust routes and validation | `crates/api/src/routes_private_browser.rs` |
| Copilot tool | `crates/core/src/agent/tools.rs`, `crates/api/src/agent_tools.rs` |
| UI | `app/private-browser/page.tsx` |
