#!/usr/bin/env bash
set -euo pipefail

APP_DIR="${APP_DIR:-/opt/place-me}"
BACKUP_DIR="${BACKUP_DIR:-/var/backups/place-me}"
DATA_DIR="${DATA_DIR:-/var/lib/place-me}"
SERVICE_USER="${SERVICE_USER:-career}"
API_ORIGIN="${PLACE_ME_API_ORIGIN:-http://127.0.0.1:4000}"
BINARY="$APP_DIR/target/release/place-me"

if [ "$(id -u)" -ne 0 ]; then
  echo "Run this as root (it restarts system services)." >&2
  exit 1
fi

if ! id "$SERVICE_USER" >/dev/null 2>&1; then
  echo "Service user $SERVICE_USER does not exist." >&2
  exit 1
fi

cd "$APP_DIR"

if ! runuser -u "$SERVICE_USER" -- git diff --quiet \
   || ! runuser -u "$SERVICE_USER" -- git diff --cached --quiet; then
  echo "The deployment checkout has uncommitted changes. Commit or stash them first." >&2
  exit 1
fi

install -d -o "$SERVICE_USER" -g "$SERVICE_USER" -m 700 "$BACKUP_DIR"

if [ -x "$BINARY" ]; then
  echo "Backing up before upgrade…"
  runuser -u "$SERVICE_USER" -- env PLACE_ME_DATA_DIR="$DATA_DIR" \
    "$BINARY" backup "$BACKUP_DIR"
else
  echo "No existing binary at $BINARY; skipping the pre-upgrade backup." >&2
fi

echo "Pulling…"
runuser -u "$SERVICE_USER" -- git fetch --prune
runuser -u "$SERVICE_USER" -- git pull --ff-only

echo "Building backend…"
runuser -u "$SERVICE_USER" -- cargo build --release -p place-me-cli

echo "Installing frontend dependencies…"
runuser -u "$SERVICE_USER" -- env PLACE_ME_API_ORIGIN="$API_ORIGIN" npm ci

echo "Building frontend…"
runuser -u "$SERVICE_USER" -- env PLACE_ME_API_ORIGIN="$API_ORIGIN" npm run build

echo "Restarting services…"
systemctl restart place-me.service place-me-web.service

echo "Waiting for health…"
for _ in $(seq 1 30); do
  if curl -fsS http://127.0.0.1:4000/health >/dev/null 2>&1 \
     && curl -fsS http://127.0.0.1:3000/ >/dev/null 2>&1; then
    echo "Updated. Backend and frontend are answering."
    exit 0
  fi
  sleep 1
done

echo "Update completed but the health checks did not pass. Inspect:" >&2
echo "  journalctl -u place-me -u place-me-web -n 80 --no-pager" >&2
exit 1
