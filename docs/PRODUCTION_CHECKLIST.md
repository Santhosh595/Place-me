# Production readiness checklist

This is a go/no-go list for a **single-reader, single-host** deployment. The
project is not multi-user software. If you need accounts, roles, tenant
isolation or horizontal scaling, stop: those are not implemented.

## Supported topology

```text
browser
  │  HTTPS 443
  ▼
Caddy / nginx (TLS, auth at the edge); starter bundle in `deploy/`
  ├── /api/*  ──────────────► place-me 127.0.0.1:4000
  └── /*      ──────────────► next      127.0.0.1:3000
```

The proxy must send `/api/*` **directly** to the Rust backend and add the
bearer token there. The Next.js rewrite cannot add an `Authorization` header,
so leaving `/api/*` to Next means every request fails with `401` once
`API_KEY` is set. This is the deployment bug the old notes did not mention.

A fully local install can keep the default `127.0.0.1` bind and no key. That is
not an internet deployment.

## Before the first deploy — hard gates

- [ ] Decide the mode. **Private internet deployment** uses `APP_ENV=production`
      and a non-empty `API_KEY`; `Config::validate` now refuses to start
      production without one.
- [ ] Generate the key locally and never paste it into a shell history:
      `openssl rand -hex 32 > /etc/place-me/api-key` then `chmod 600`.
- [ ] Put it in the service environment file as `API_KEY=...` (mode `600`), not
      in `config.yaml`, not in the repo, not in a container image layer.
- [ ] Bind both services to loopback: `PLACE_ME_BIND=127.0.0.1:4000` and
      `PORT=3000`.
- [ ] Firewall: allow `443` only. Do not expose `3000` or `4000`.
- [ ] TLS certificate and renewal are working at the proxy. HSTS belongs at the
      proxy, not in the app, because the app never sees TLS.
- [ ] Proxy adds `Authorization: Bearer <key>` for `/api/*` and passes the
      request to the backend. Verify with the 401/200 test below.
- [ ] `PLACE_ME_CORS_ALLOWED_ORIGINS` is either unused (same-origin through the
      proxy) or set to the exact public origin. Never enable
      `cors.allow_any_origin`.
- [ ] Data directory is owned by the service user, mode `700`; database files
      are `600`.
- [ ] `APP_ENV=production`; demo seeding is refused in this mode.
- [ ] Optional: enable Settings → App lock if people share the desktop session.
      It is not a substitute for the proxy's `API_KEY`, because a bearer token
      still bypasses the password and the cookie is not `Secure` on plain HTTP.

## Consent and egress

- [ ] `agent_settings.external_consent` is **false** unless the reader has
      explicitly agreed to send task text to the configured provider.
- [ ] `PLACE_ME_LLM_CONSENT` is unset unless the reader has agreed to send
      offer letters to the trust LLM.
- [ ] SMTP, Telegram, Discord and Ntfy variables are unset unless that channel
      is intentionally enabled. Configuring a channel is consent for that
      channel.
- [ ] Web research is used only with external consent on. The backend now
      refuses it otherwise, including with a local model.
- [ ] Review `docs/limitations.md` with the reader before exposing the app.

## Verification commands

Run these on the deployed host, not on a developer machine.

```bash
place-me doctor
place-me verify
cargo xtask verify                 # from a checkout; not needed on the host
npm audit --omit=dev               # must print 0 vulnerabilities
curl -fsS https://example.com/health
curl -fsS https://example.com/ready

# Auth edge: the backend must reject an unauthenticated direct API call
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:4000/applications
# expected with API_KEY set: 401
# expected with no key on loopback: 200

# Public path: the proxy must add the bearer token
curl -fsS https://example.com/api/applications >/dev/null

# Headers
curl -sI https://example.com/ | grep -iE \
  'strict-transport|content-security|x-content-type|x-frame|referrer|permissions|cross-origin'
```

Expected headers: `Strict-Transport-Security` from the proxy;
`Content-Security-Policy`, `X-Content-Type-Options`, `X-Frame-Options`,
`Referrer-Policy`, `Permissions-Policy` and `Cross-Origin-Opener-Policy` from
Next.js.

## Backups and recovery

- [ ] A nightly backup runs outside the data directory:
      `place-me backup /var/backups/place-me/`.
- [ ] The backup directory is mode `700` and on a different disk or host.
- [ ] A **restore drill has been completed**, not just a backup listed:
      restore into a scratch data directory, start on a spare port, verify.
- [ ] Retention keeps more than one generation and the copy is encrypted at rest.
- [ ] A pre-upgrade backup is taken before replacing the binary.

## Monitoring and operations

- [ ] systemd (or equivalent) restarts on failure; `Restart=on-failure`,
      `RestartSec=5`.
- [ ] `/health` is probed by the supervisor or an external check.
- [ ] Disk space is monitored. The database is small; the WAL and pre-migration
      backups are the growth paths.
- [ ] Logs go to journald or a file with rotation; no secret is logged.
- [ ] The API key rotation procedure is written down: update the proxy env,
      restart the proxy, update the service env, restart the backend.
- [ ] There is a rollback binary and a known-good backup.

## Known limits that remain after this checklist

- No multi-user auth, roles or session isolation. The optional app lock is one
  shared credential (PIN or password) for one machine, with no recovery beyond
  deleting `app-lock.json` as the service user.
- Agent prompts hide personal details by default, but redaction is pattern-based
  and cannot catch every name, address or ID form.
- API keys are plaintext in the environment and local SQLite; no OS keyring.
- No TLS inside the app; the proxy is mandatory.
- Trust scoring is advisory. Validation v2 measured F1 45.5%; do not present it
  as a fraud guarantee.
- Scanned PDF OCR covers up to 10 pages; longer scans are truncated. Only a
  two-page image-only fixture has been measured.
- The rate limiter sees the proxy's loopback address unless trusted-proxy
  forwarding is added. That is acceptable for one reader and not for a crowd.
- The page assistant UI exists on Applications and Opportunities only; the
  other page keys have no control yet. It has not been load-tested.

## No-go conditions

Do not deploy publicly if any of these is true:

- `APP_ENV=production` is set without `API_KEY`.
- Ports `3000` or `4000` are reachable from the internet.
- TLS is missing or the certificate is self-signed for public users.
- `/api/*` is left to Next without a proxy-injected token.
- Any consent toggle is on without the reader's explicit agreement.
- No successful restore drill exists.
