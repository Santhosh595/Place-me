# Known limitations

Place Me is a single-user, local-first app. These limits are deliberate or
measured; they are not bugs waiting on a patch. Read this before exposing an
install to other people or trusting a verdict as a fact.

## Scope and access

- **One reader, one machine.** There are no accounts, roles, tenant isolation,
  or per-user sessions. The optional app lock is one shared credential: a 4–6
  digit PIN or a 12+ character password, with lockout and an idle timeout.
- **Secrets are local.** Provider keys are stored plaintext in the local SQLite
  database, not in an OS keyring. They are never logged and never leave the
  machine unless you enable a provider.
- **No TLS in the app.** For phone access, put a TLS-terminating proxy in front
  (`PLACE_ME_PUBLIC_ORIGIN` + Tailscale Serve). The app binds loopback by
  default; with `API_KEY` set, only bearer-authenticated requests pass.
- **Rate limiting sees the proxy.** Behind a reverse proxy the limiter observes
  the proxy's loopback peer unless trusted-proxy forwarding is configured. That
  is acceptable for one reader, not for a crowd.
- **No Postgres and no multi-writer SQLite.** One process owns the database.
  Remote access is a proxy, not horizontal scaling.

## Trust analysis

- **Advisory, not a guarantee.** Validation v2 measured F1 45.5%. The rules are
  conservative: a match can raise a verdict, but a missing match does not prove
  an offer is genuine.
- **Known false positives and negatives:** currency parsing (non-`USD` amounts
  and symbol placement), clause-scoped negation (a denial in one clause does
  not cancel a request in another), and reserved-domain checks keyed on the
  public suffix. For example `careers.example.com` is under `example.com` whose
  TLD is `com`, so the reserved-TLD rule does not cover it; RFC 2606's
  second-level `example.com` reservation is a separate rule. The rule pack is
  not tuned against the examples used to report these.
- **No live model call by default.** `crates/trust/src/llm.rs` is an experimental
  explanation layer; a live route only invokes it when a provider is configured
  and consent has been granted via `PLACE_ME_LLM_CONSENT`.

## Web research

- Two fixed hosts only — Remotive and Arbeitnow — with a maximum of two calls
  per task. Other job boards are reachable through their own connectors, not
  through the Copilot web-research tool.
- The boards are public and rate-limited. A failed call leaves the other
  board's results intact; repeated retries are deliberately not performed.

## Documents

- Scanned-PDF OCR handles at most 10 pages; longer scans are truncated. Only a
  two-page image-only fixture has been measured, so accuracy on dense or noisy
  scans is unverified.

## Notifications and MCP

- In-app notifications work offline. Browser push permission is stored by the
  browser only — **message delivery is not implemented yet**; phone alerts use
  an ntfy topic instead.
- The MCP endpoint is stateless by design: `GET` returns 405 (no stream) and
  `DELETE` returns 200 with no body. Sessions are not offered.

## Verification coverage

- Linux CI runs the full toolchain. macOS and Windows CI also exercise their
  one-line installers end to end, but with `--no-start`/`-NoStart`: the app is
  built, not launched.
- `update.sh`'s rollback trap is tested against a scratch git repo, not a
  running stack; a live update/restart still needs a human watch.
