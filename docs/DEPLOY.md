# Deploying

Place Me is a single binary and one SQLite file. There is no server fleet, no
message broker and no external database to operate.

## What ships

```
place-me              the binary
<data-dir>/
  place-me.db         the database
  place-me.db-wal     write-ahead log
  place-me.db-shm     shared memory index
  *.bak                pre-migration backups
```

The data directory defaults to the per-OS location:

| OS | Path |
| --- | --- |
| Linux | `$XDG_DATA_HOME/place-me` or `~/.local/share/place-me` |
| macOS | `~/Library/Application Support/place-me` |
| Windows | `%APPDATA%\place-me` |

`place-me doctor` prints the resolved path.

## Install

```bash
cargo build --release --bin place-me
install -m 0755 target/release/place-me /usr/local/bin/place-me
```

The release profile uses `opt-level = 3`, fat LTO and one codegen unit. That is a
deliberate trade: a slower build for a faster binary, on a service that is
expected to run for months.

## Run

```bash
place-me start
```

This opens the database, applies migrations, binds the socket and starts the
background worker. A pre-migration backup is taken first if the database already
has content.

The worker is not optional. `POST /sources/{id}/sync` queues a job and returns an
id; without the runner nothing would execute it, so the endpoint would report
success for work that never happened.

### As a service

```ini
# /etc/systemd/system/place-me.service
[Unit]
Description=Place Me
After=network-online.target

[Service]
Type=simple
User=place-me
EnvironmentFile=/etc/place-me/env
ExecStart=/usr/local/bin/place-me start --bind 127.0.0.1:4000
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
```

On SIGTERM the server stops accepting, drains in-flight requests and stops the
worker together, bounded by a grace period. They share one shutdown signal on
purpose: if they were independent, a job could be interrupted mid-write while the
server was already reporting itself as down.

### Behind a reverse proxy

Bind to loopback and let the proxy terminate TLS. Set `API_KEY`, because
`/health` is the only endpoint reachable without it. Production refuses to start
without a non-empty key.

**The proxy must route `/api/*` directly to the backend and add the bearer
token.** The Next.js rewrite cannot inject an `Authorization` header, so a
deployment that leaves `/api/*` to Next returns `401` for every data request.

```caddyfile
career.example.com {
    encode zstd gzip

    handle_path /api/* {
        reverse_proxy 127.0.0.1:4000 {
            header_up Authorization "Bearer {env.PLACE_ME_API_KEY}"
        }
    }

    handle {
        reverse_proxy 127.0.0.1:3000
    }
}
```

Set `PLACE_ME_API_KEY` in Caddy's environment file, not on the command line.
The same key goes in the backend service environment. If the frontend ever calls
the backend cross-origin instead, also set
`PLACE_ME_CORS_ALLOWED_ORIGINS=https://career.example.com`; never use
`allow_any_origin`.

`handle_path` strips `/api` before the request reaches the backend. Plain
`handle /api/*` sends `/api/applications` to a backend that only knows
`/applications`, so the path would 404 even though the token was correct.

A complete bundle lives in `deploy/` (systemd units, Caddyfile, environment
examples, update script). Its README is `deploy/README.md`.
Complete go/no-go list: `docs/PRODUCTION_CHECKLIST.md`.

## Demo data

```bash
place-me seed-demo
```

Refused when `APP_ENV=production`. Demo rows in a live database inflate every count
on the dashboard, and once mixed in there is no way to tell six fake opportunities
from six real ones. The refusal happens before the database file is created.

## Configuration

Environment variables use a `PLACE_ME_` prefix. Nested sections use `_` where
`config.yaml` uses `.`:

```
PLACE_ME_RATE_LIMIT_BURST=100          -> rate_limit.burst
PLACE_ME_RETENTION_JOB_HISTORY_DAYS=30 -> retention.job_history_days
```

Only known section prefixes are rewritten. A blanket `_` to `.` replacement would
turn `rate_limit_burst` into `rate.limit.burst`, which matches nothing — the
override would be silently dropped and the default kept, which looks exactly like
it worked.

`config.yaml` next to the binary takes the same paths, and the environment wins
over the file. See `.env.example` for the full list.

Secrets are read only from the environment, never from the config file, and are
redacted from `doctor` and `/metrics`.

## Backups

```bash
place-me backup ~/backups/                # timestamped VACUUM INTO inside the dir
place-me backup ~/backups/named.db         # or an explicit file name
place-me restore ~/backups/place-me.db     # validates the schema first
```

A destination that is an existing directory gets
`place-me-YYYYMMDD-HHMMSS.db` inside it, with a counter suffix on a same-second
collision. The backup is written mode `600`: it holds the same provider keys as
the live database.

A backup is a consistent snapshot taken with `VACUUM INTO`, not a file copy, so it
cannot capture a half-written transaction.

Restore refuses to overwrite a database that holds rows unless given `--force`. It
asks the database rather than checking file size: the file is always non-empty by
the time restore runs, and in WAL mode the sidecar alone pushes a zero-row
database past any byte threshold.

Restore closes the pool and removes the `-wal` and `-shm` sidecars before copying.
Leaving them in place lets SQLite replay the previous contents over the new file,
so the restore appears to succeed and then reverts.

Migrations also take a timestamped backup before applying. Two backups in the same
second get a counter suffix rather than colliding.

### Scheduling

```cron
0 3 * * * place-me backup /var/backups/place-me
```

Keep more than one. A backup you have not restored from is a hypothesis.

## Verifying a deployment

```bash
place-me doctor        # config, data dir permissions, per-source health
place-me verify        # consistency report; non-zero exit if problems found
curl -s localhost:4000/health
curl -s localhost:4000/verify
```

`place-me verify` exits non-zero when it finds problems, so
`place-me verify && deploy-next` does the right thing.

It reports the same thing `GET /verify` does. Both call one implementation, because
two implementations of "is this database healthy" would eventually disagree — and
the CLI is what you run when the endpoint is not reachable.

## Upgrading

1. `place-me backup <path>`
2. Replace the binary
3. `place-me start`

Migrations are embedded in the binary and embedded migrations run on open, taking
their own backup first. There is no separate migration step to forget.

## Operational limits

| Setting | Default | Notes |
| --- | --- | --- |
| Job tick | 30s | How often the runner looks for work |
| Job batch | 10 | Jobs claimed per tick |
| Max attempts | 5 | Then the job is marked failed |
| Retry base | 60s | Doubling, capped |
| Retry cap | 3600s | |
| Stale lock | 900s | A claimed job older than this is reclaimed on boot |
| Job retention | 30 days | |

A job whose worker died is recovered on the next tick and run again, so a crash
costs one attempt rather than the job.

## Disk

The database is small: demo data is well under a megabyte. Growth comes from the
write-ahead log and from pre-migration backups, which accumulate one per
migration.

To reclaim space:

```bash
rm -rf target/debug      # 3-4 GB, fully reproducible
rm -rf .next             # frontend build output
```

A WAL checkpoint keeps the `-wal` file from growing without bound during heavy
syncs; the pool does this on close.

## Not supported

- Postgres. The repository layer is the seam where it would go, but there is no
  Postgres implementation and no test run against one.
- Multiple processes writing one database file. SQLite handles it with WAL, but the
  background worker assumes a single runner.
- Running the frontend on a different origin without adding it to
  `PLACE_ME_CORS_ALLOWED_ORIGINS`.