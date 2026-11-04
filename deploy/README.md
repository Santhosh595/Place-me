# Production bundle

A single-reader Linux deployment: Caddy terminates TLS, the Rust API and the
Next.js frontend run as systemd services on loopback, and SQLite lives under
`/var/lib/career-os`.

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
sudo mkdir -p /opt/career-os
sudo chown -R career:career /opt/career-os
sudo install -d -o root -g root -m 700 /etc/career-os
sudo install -d -o career -g career -m 700 /var/backups/career-os
```

Put the checkout in `/opt/career-os`. The services use that path; if you choose
another path, update the units and `APP_DIR` when running the update script.

## 2. Secrets

```bash
sudo sh -c 'openssl rand -hex 32 > /etc/career-os/api-key'
sudo chmod 600 /etc/career-os/api-key
```

Create the two environment files from the examples:

```bash
sudo cp deploy/career-os.env.example /etc/career-os/career-os.env
sudo cp deploy/web.env.example /etc/career-os/web.env
sudo chmod 600 /etc/career-os/career-os.env /etc/career-os/web.env
sudo chown root:career /etc/career-os/career-os.env /etc/career-os/web.env
```

Put the generated key into `/etc/career-os/career-os.env` as `API_KEY=...`.
Put the same value into `/etc/career-os/caddy.env` as
`CAREER_OS_API_KEY=...` (mode 600). Never commit either file.

Copy Caddy's environment into the Caddy service:

```bash
sudo systemctl edit caddy
```

```ini
[Service]
EnvironmentFile=/etc/career-os/caddy.env
```

## 3. Build once

```bash
cd /opt/career-os
sudo -u career cargo build --release -p career-os-cli
sudo -u career env CAREER_OS_API_ORIGIN=http://127.0.0.1:4000 npm ci
sudo -u career env CAREER_OS_API_ORIGIN=http://127.0.0.1:4000 npm run build
```

`CAREER_OS_API_ORIGIN` is read by `next.config.ts` at build time. A production
server started with a different value still uses the rewrite baked into this
build.

Requirements on the host: Rust stable, Node.js 20+, npm, Caddy, curl, and a
Chrome/Chromium executable (`/usr/bin/google-chrome`, `/usr/bin/chromium`, or
`CAREER_OS_CHROME=/path/to/chrome`). `playwright-core` is installed by `npm ci`
and does not download a browser by itself.

The browser worker runs as the `career` user, writes only under
`/var/lib/career-os/browser`, and needs W+X memory because Node and Chrome JIT.
`MemoryDenyWriteExecute` is therefore off in the unit; the other hardening
directives stay on. Confirm a visible Chrome window can start under the unit
before relying on the feature. If it cannot, fix the sandbox or use a dedicated
Chrome binary; do not disable Chrome's own sandbox.

## 4. Services

```bash
sudo cp deploy/career-os.service deploy/career-os-web.service \
  deploy/career-os-backup.service deploy/career-os-backup.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now career-os.service career-os-web.service
sudo systemctl enable --now career-os-backup.timer
sudo systemctl status career-os.service career-os-web.service --no-pager
systemctl list-timers career-os-backup.timer --no-pager
```

The backup timer runs daily at 03:00 with up to five minutes of jitter, and
`Persistent=true` runs a missed backup after downtime. It writes a timestamped
`VACUUM INTO` snapshot under `/var/backups/career-os`. A backup that has not been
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
cd /opt/career-os
sudo deploy/update.sh
```

The script refuses a dirty checkout, backs up the database with the current
binary, pulls with `--ff-only`, rebuilds both halves, restarts both services and
waits for `/health` and `/` to answer. It leaves the previous binary in
`target/release/career-os` only until the next build; keep a known-good binary
and a database backup for rollback.

Useful overrides:

```bash
sudo APP_DIR=/srv/career-os DATA_DIR=/srv/career-os-data BACKUP_DIR=/srv/backups deploy/update.sh
```

## Rollback

```bash
sudo systemctl stop career-os-web career-os
sudo -u career git checkout <known-good-tag-or-commit>
sudo -u career env CAREER_OS_API_ORIGIN=http://127.0.0.1:4000 npm run build
sudo systemctl start career-os career-os-web
```

If the database migration is the problem, restore the pre-upgrade backup with
`career-os restore --force <backup>` while both services are stopped, then start
the known-good binary. A restore against a running service is not supported.

## Not covered

- Multi-user accounts, roles or tenant isolation.
- Secret managers or OS keyrings; keys are plaintext in the environment files.
- Postgres, horizontal scaling or multiple writers.
- SMTP/Telegram/Discord delivery proof; those need real credentials.
