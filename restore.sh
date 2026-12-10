#!/usr/bin/env bash
#
# restore.sh — apply a staged cloud restore: stop the stack, back up
# the current database beside it, swap in the staged files, restart.
#
#   ./restore.sh <staging-dir>
#
# The staging directory (default <data dir>/restore-staging) is written
# by the API's restore endpoint after it has decrypted and verified
# the bundle: manifest.json, place-me.db, secret.key. This script is
# the only thing that touches the live database file, and it does so
# with the server stopped — the same discipline update.sh uses.
#
# Safety properties:
#   - Refuses to run without a manifest (nothing staged).
#   - The current database and secret.key are copied to timestamped
#     .pre-restore backups before anything is replaced, so a bad
#     restore is undoable by hand.
#   - WAL/SHM sidecars of the old database are removed, never kept:
#     a stale -wal replayed over the new file would silently undo
#     the restore.
#   - On any failure after the stop, the previous stack is started
#     again so the user is never left with no app.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"

# Same env loading as run.sh/update.sh, so the data dir cannot drift.
if [[ -f .env ]]; then
  set -a; . ./.env; set +a
elif [[ -f .env.example ]]; then
  set -a; . ./.env.example; set +a
fi
unset PYTHONPATH || true

DATA_DIR="${PLACE_ME_DATA_DIR:-${HOME}/.local/share/place-me}"
PIDFILE="${PLACE_ME_PIDFILE:-${DATA_DIR}/run.pids}"
SUPERVISOR_FILE="${DATA_DIR}/run.pid"
PORTFILE="${DATA_DIR}/run.ports"
LOG="${DATA_DIR}/restore.log"
mkdir -p "$DATA_DIR"
touch "$LOG"
chmod 600 "$LOG" 2>/dev/null || true

STAGING="${1:-${DATA_DIR}/restore-staging}"
DB_PATH="${DATA_DIR}/place-me.db"
KEY_PATH="${DATA_DIR}/secret.key"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
STOPPED=0
SUCCESS=0

log() { printf '\n\033[1m==> %s\033[0m\n' "$*" | tee -a "$LOG"; }
die() { printf '\n\033[31mFATAL: %s\033[0m\n' "$*" >&2 | tee -a "$LOG"; exit 1; }

start_stack() {
  # setsid: survive this script's unit exiting (see update.sh).
  if command -v setsid >/dev/null 2>&1; then
    PLACE_ME_SKIP_BUILD=1 setsid nohup ./run.sh >> "$LOG" 2>&1 < /dev/null &
  else
    PLACE_ME_SKIP_BUILD=1 nohup ./run.sh >> "$LOG" 2>&1 < /dev/null &
  fi
  echo "$!" > "${DATA_DIR}/restore-supervisor.pid"
  chmod 600 "${DATA_DIR}/restore-supervisor.pid" 2>/dev/null || true
}

on_exit() {
  local code=$?
  if [[ "$code" -ne 0 && "$STOPPED" -eq 1 && "$SUCCESS" -ne 1 ]]; then
    printf '\nRestore failed; restarting the previous stack.\n' | tee -a "$LOG" >&2
    start_stack || true
  fi
  return 0
}
trap on_exit EXIT

[[ -f "${STAGING}/manifest.json" ]] || die "nothing staged at ${STAGING}; choose a backup in Settings → Backup first"
[[ -f "${STAGING}/place-me.db" ]] || die "staged restore is missing place-me.db"
[[ -f "${STAGING}/secret.key" ]] || die "staged restore is missing secret.key"

# Validate the staged database before touching the live one.
if command -v sqlite3 >/dev/null 2>&1; then
  sqlite3 "${STAGING}/place-me.db" "SELECT name FROM sqlite_master WHERE type='table' AND name='_sqlx_migrations';" \
    | grep -q _sqlx_migrations || die "the staged file is not a Place Me database"
fi

# --- stop the running stack (same PID discipline as update.sh) ---
log "Stopping the running stack"
stop_pid() {
  local pid="$1"
  [[ -n "$pid" ]] || return 0
  kill -0 "$pid" 2>/dev/null || return 0
  local cmd
  if [[ -r "/proc/${pid}/cmdline" ]]; then
    cmd="$(tr '\0' ' ' < "/proc/${pid}/cmdline" 2>/dev/null || true)"
  else
    cmd="$(ps -p "$pid" -o command= 2>/dev/null || true)"
  fi
  case "$cmd" in
    *run.sh*|*place-me*|*next-server*|*next\ start*|*npm*start*) ;;
    *) printf 'Skipping PID %s; it is not a Place Me process.\n' "$pid" | tee -a "$LOG"; return 0 ;;
  esac
  kill "$pid" 2>/dev/null || true
}
if [[ -f "$SUPERVISOR_FILE" ]]; then
  stop_pid "$(cat "$SUPERVISOR_FILE" 2>/dev/null || true)"
fi
if [[ -f "$PIDFILE" ]]; then
  while IFS= read -r pid; do stop_pid "$pid"; done < "$PIDFILE"
fi
BACKEND_PORT="${PLACE_ME_PORT:-4000}"
FRONTEND_PORT="${PORT:-3000}"
port_in_use() {
  local port="$1"
  if command -v ss >/dev/null 2>&1; then
    ss -ltn 2>/dev/null | grep -qE "[:.]${port}[[:space:]]"
  elif command -v lsof >/dev/null 2>&1; then
    lsof -nP -iTCP:"${port}" -sTCP:LISTEN >/dev/null 2>&1
  else
    return 1
  fi
}
for ((i = 0; i < 40; i++)); do
  if ! port_in_use "$BACKEND_PORT" && ! port_in_use "$FRONTEND_PORT"; then break; fi
  sleep 0.25
done
rm -f "$SUPERVISOR_FILE" "$PIDFILE" "$PORTFILE"
STOPPED=1

# --- preserve the current state before replacing anything ---
log "Backing up the current database and secret.key"
mkdir -p "${DATA_DIR}/backups"
if [[ -f "$DB_PATH" ]]; then
  if command -v sqlite3 >/dev/null 2>&1; then
    sqlite3 "$DB_PATH" ".backup '${DATA_DIR}/backups/place-me.db.${STAMP}.pre-restore.bak'"
  else
    cp "$DB_PATH" "${DATA_DIR}/backups/place-me.db.${STAMP}.pre-restore.bak" || true
  fi
  chmod 600 "${DATA_DIR}/backups/place-me.db.${STAMP}.pre-restore.bak" 2>/dev/null || true
fi
if [[ -f "$KEY_PATH" ]]; then
  cp "$KEY_PATH" "${DATA_DIR}/backups/secret.key.${STAMP}.pre-restore.bak" || true
  chmod 600 "${DATA_DIR}/backups/secret.key.${STAMP}.pre-restore.bak" 2>/dev/null || true
fi

# --- swap in the staged files ---
log "Installing the restored database and secret.key"
# WAL/SHM describe the OLD database; leaving them would replay the
# pre-restore contents over the new file on next open.
rm -f "${DB_PATH}-wal" "${DB_PATH}-shm"
cp "${STAGING}/place-me.db" "${DB_PATH}.restore-tmp"
mv "${DB_PATH}.restore-tmp" "$DB_PATH"
cp "${STAGING}/secret.key" "${KEY_PATH}.restore-tmp"
mv "${KEY_PATH}.restore-tmp" "$KEY_PATH"
chmod 600 "$DB_PATH" "$KEY_PATH" 2>/dev/null || true

# Staging is consumed: a second apply must stage again, not re-apply.
rm -rf "$STAGING"

log "Starting Place Me with the restored data"
start_stack
SUPERVISOR_PID="$(cat "${DATA_DIR}/restore-supervisor.pid" 2>/dev/null || true)"

read_ports() {
  if [[ -f "$PORTFILE" ]]; then
    . "$PORTFILE"
  fi
}
for ((i = 0; i < 240; i++)); do
  if [[ -n "$SUPERVISOR_PID" ]] && ! kill -0 "$SUPERVISOR_PID" 2>/dev/null; then
    die "the stack supervisor exited early; see ${LOG}"
  fi
  read_ports
  if curl -fsS -o /dev/null --max-time 2 "http://127.0.0.1:${BACKEND_PORT}/health" 2>/dev/null; then
    SUCCESS=1
    log "Restore complete. Place Me is running again (previous data kept in ${DATA_DIR}/backups)."
    exit 0
  fi
  sleep 0.5
done
die "the app did not come back after restore; see ${LOG}"
