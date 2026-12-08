# Security policy

## Reporting a vulnerability

Please report security issues privately — do not open a public issue with
exploit details, credentials, or personal data.

- Use GitHub's **Report a vulnerability** button on the Security tab of this
  repository, or
- contact the maintainer directly.

Please include: affected version/commit, steps to reproduce, impact, and any
logs with tokens and personal details redacted. We will acknowledge receipt,
investigate, and coordinate a fix and disclosure timeline with you.

## Scope and threat model

Place Me is a **single-user, loopback-first** local app. Please read these
boundaries before reporting, so effort goes to real issues:

- **In scope:** authentication or CSRF bypass on the HTTP surface, SSRF in
  outbound fetches, path traversal or unsafe file handling, secret leakage in
  logs/API responses, installer/updater integrity, unsafe HTML/script
  injection in the UI.
- **By design (documented):** one shared app-lock password with no accounts,
  MFA, or recovery flow; provider API keys stored in the local SQLite file
  (mode 600) rather than an OS keyring; no multi-user isolation.
- **Out of scope:** attacks that already require control of the user's OS
  account or unlocked disk; third-party connector uptime/schema changes;
  “missing” features such as cloud sync.

## Hardening guidance for deployments

- Set an app-lock password or `API_KEY` **before** exposing the app beyond
  loopback; the server refuses to boot exposed without one.
- Publish phone access only via Tailscale Serve on your own tailnet — never
  `tailscale funnel`, never the backend port directly.
  See [`docs/REMOTE_ACCESS.md`](docs/REMOTE_ACCESS.md).
- If you send phone alerts via a public ntfy server, treat the topic name
  as a public address: use a long random topic or your own ntfy server.
- Keep `.env`, databases, and backups out of git and encrypted at rest.
- Prefer full-disk encryption on the host machine.

Hardening defaults in code: SSRF-safe fetching (DNS + redirect validation,
private/reserved ranges blocked, timeouts), PBKDF2-HMAC-SHA256 app-lock
passwords (600k iterations), constant-time token comparison, strict security
headers, no telemetry.
