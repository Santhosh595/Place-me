# Production bundle

A single-reader Linux deployment: Caddy terminates TLS, the Rust API and the
Next.js frontend run as systemd services on loopback, and SQLite lives under
`/var/lib/place-me`.

This bundle has not been installed on this machine. The Caddyfile validates with
Caddy 2 and the systemd units pass `systemd-analyze verify` with substituted
paths, but no service was started. Treat the commands as a tested shape, not a
completed deployment. The go/no-go list is `docs/PRODUCTION_CHECKLIST.md`.

## Topology

```text
browser
  │ HTTPS 443
  ▼
Caddy
  ├── /api/*      → 127.0.0.1:4000  (strips /api, adds Authorization)
  ├── /health     → 127.0.0.1:4000
  ├── /ready      → 127.0.0.1:4000
  └── /*          → 127.0.0.1:3000
```

The backend and frontend are never exposed directly.

## 1. Users and directories

```bash
sudo useradd --system --create-home --shell /usr/sbin/nologin career
sudo mkdir -p /opt/place-me
sudo chown -R career:career /opt/place-me
sudo install -d -o root -g root -m 700 /etc/place-me
sudo install -d -o career -g career -m 700 /var/backups/place-me
```

Put the checkout in `/opt/place-me`. The services use that path; if you choose
another path, update the units and `APP_DIR` when running the update script.

## 2. Secrets

```bash
sudo sh -c 'openssl rand -hex 32 > /etc/place-me/api-key'
sudo chmod 600 /etc/place-me/api-key
```

Create the two environment files from the examples:

```bash
sudo cp deploy/place-me.env.example /etc/place-me/place-me.env
sudo cp deploy/web.env.example /etc/place-me/web.env
sudo chmod 600 /etc/place-me/place-me.env /etc/place-me/web.env
sudo chown root:career /etc/place-me/place-me.env /etc/place-me/web.env
```

Put the generated key into `/etc/place-me/place-me.env` as `API_KEY=...`.
Put the same value into `/etc/place-me/caddy.env` as
`PLACE_ME_API_KEY=...` (mode 600). Never commit either file.

Copy Caddy's environment into the Caddy service:

```bash
sudo systemctl edit caddy
```

```ini
[Service]
EnvironmentFile=/etc/place-me/caddy.env
```

## 3. Build once

```bash
cd /opt/place-me
sudo -u career cargo build --release -p place-me-cli
sudo -u career env PLACE_ME_API_ORIGIN=http://127.0.0.1:4000 npm ci
sudo -u career env PLACE_ME_API_ORIGIN=http://127.0.0.1:4000 npm run build
```

`PLACE_ME_API_ORIGIN` is read by `next.config.ts` at build time. A production
server started with a different value still uses the rewrite baked into this
build.

Requirements on the host: Rust stable, Node.js 20+, npm, Caddy, curl, and a
Chrome/Chromium executable (`/usr/bin/google-chrome`, `/usr/bin/chromium`, or
`PLACE_ME_CHROME=/path/to/chrome`). `playwright-core` is installed by `npm ci`
and does not download a browser by itself.

The browser worker runs as the `career` user, writes only under
`/var/lib/place-me/browser`, and needs W+X memory because Node and Chrome JIT.
`MemoryDenyWriteExecute` is therefore off in the unit; the other hardening
directives stay on. Confirm a visible Chrome window can start under the unit
before relying on the feature. If it cannot, fix the sandbox or use a dedicated
Chrome binary; do not disable Chrome's own sandbox.

## 4. Services

```bash
sudo cp deploy/place-me.service deploy/place-me-web.service \
  deploy/place-me-backup.service deploy/place-me-backup.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now place-me.service place-me-web.service
sudo systemctl enable --now place-me-backup.timer
sudo systemctl status place-me.service place-me-web.service --no-pager
systemctl list-timers place-me-backup.timer --no-pager
```

The backup timer runs daily at 03:00 with up to five minutes of jitter, and
`Persistent=true` runs a missed backup after downtime. It writes a timestamped
`VACUUM INTO` snapshot under `/var/backups/place-me`. A backup that has not been
restored from is still a hypothesis; do the restore drill in
`docs/PRODUCTION_CHECKLIST.md`.

The backend applies migrations on start and takes its own pre-migration backup.
`APP_ENV=production` refuses to start without `API_KEY`.

## 5. Caddy

```bash
sudo cp deploy/Caddyfile /etc/caddy/Caddyfile
sudoedit /etc/caddy/Caddyfile       # replace career.example.com
sudo caddy validate --config /etc/caddy/Caddyfile
sudo systemctl reload caddy
```

`handle_path /api/*` is deliberate: it strips `/api` before proxying. Plain
`handle /api/*` would send `/api/applications` to a backend that only knows
`/applications`, producing a 404.

## 6. Verify

```bash
# Backend rejects a direct request when API_KEY is set.
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:4000/applications
# 401

# Public path works and the proxy added the token.
curl -fsS https://career.example.com/api/applications >/dev/null

curl -fsS https://career.example.com/health
curl -fsS https://career.example.com/ready
```

Also complete the restore drill and backup checks in
`docs/PRODUCTION_CHECKLIST.md`. Do not call the deployment finished until that
list is signed off.

## 7. Update

```bash
cd /opt/place-me
sudo deploy/update.sh
```

The script refuses a dirty checkout, backs up the database with the current
binary, pulls with `--ff-only`, rebuilds both halves, restarts both services and
waits for `/health` and `/` to answer. It leaves the previous binary in
`target/release/place-me` only until the next build; keep a known-good binary
and a database backup for rollback.

Useful overrides:

```bash
sudo APP_DIR=/srv/place-me DATA_DIR=/srv/place-me-data BACKUP_DIR=/srv/backups deploy/update.sh
```

## Rollback

```bash
sudo systemctl stop place-me-web place-me
sudo -u career git checkout <known-good-tag-or-commit>
sudo -u career env PLACE_ME_API_ORIGIN=http://127.0.0.1:4000 npm run build
sudo systemctl start place-me place-me-web
```

If the database migration is the problem, restore the pre-upgrade backup with
`place-me restore --force <backup>` while both services are stopped, then start
the known-good binary. A restore against a running service is not supported.

## Not covered

- Multi-user accounts, roles or tenant isolation.
- Secret managers or OS keyrings; keys are plaintext in the environment files.
- Postgres, horizontal scaling or multiple writers.
- SMTP/Telegram/Discord delivery proof; those need real credentials.
