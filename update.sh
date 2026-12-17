#!/usr/bin/env bash
#
# update.sh — back up, fast-forward, rebuild, and restart Place Me.
#
#   ./update.sh --check     report whether the checkout is behind (exit 10 = yes)
#   ./update.sh             ask, then update
#   ./update.sh --yes       update without asking
#   ./update.sh --auto      quiet, non-interactive (for a timer)
#
# The database and every user-created record live in PLACE_ME_DATA_DIR and are
# never replaced. Only tracked files are updated; a dirty checkout is refused.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"

MODE="interactive"
QUIET=0
for arg in "$@"; do
  case "$arg" in
    --check) MODE="check" ;;
    --yes) MODE="yes" ;;
    --auto) MODE="auto"; QUIET=1 ;;
    --quiet) QUIET=1 ;;
    -h|--help)
      sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) printf 'unknown option: %s\n' "$arg" >&2; exit 2 ;;
  esac
done

log() { [[ "$QUIET" == "1" ]] || printf '\n\033[1m==> %s\033[0m\n' "$*"; }
say() { [[ "$QUIET" == "1" ]] || printf '%s\n' "$*"; }
die() { printf '\n\033[31mFATAL: %s\033[0m\n' "$*" >&2; exit 1; }

# Same env loading as run.sh, so ports and the data directory cannot drift.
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
LOG="${DATA_DIR}/update.log"
BACKEND_PORT="${PLACE_ME_PORT:-4000}"
FRONTEND_PORT="${PORT:-3000}"
BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
DB_PATH="${PLACE_ME_DB:-${DATA_DIR}/place-me.db}"
mkdir -p "$DATA_DIR"
touch "$LOG"
chmod 600 "$LOG" 2>/dev/null || true

# Durable progress: the Updates page polls update-progress.json, which must
# survive the restart (the old server dies mid-update; the new one reads
# this file to report the outcome). Written atomically via tmp + mv.
PROGRESS_FILE="${DATA_DIR}/update-progress.json"
RUN_ID="${PLACE_ME_UPDATE_RUN_ID:-run-$(date -u +%Y%m%dT%H%M%S)-$$}"
STARTED_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
PHASE="init"
PCT="0"
NEW_HEAD=""
FINISHED=0
STOPPED=0
SUCCESS=0
UPDATE_PID=""

if [[ "${PLACE_ME_UPDATE_FROM_API:-0}" == "1" ]]; then
  exec >>"$LOG" 2>&1
fi

sanitize_json() {
  printf '%s' "$1" | tr '\n\r\t"' '   ' | cut -c1-240
}

emit_progress() {
  local state="$1" phase="$2" pct="$3" message="$4" error="${5:-}"
  PHASE="$phase"
  PCT="$pct"
  local finished=""
  if [[ "$state" == "done" || "$state" == "failed" ]]; then
    finished="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  fi
  local tmp="${PROGRESS_FILE}.tmp.$$"
  printf '{"runId":"%s","state":"%s","phase":"%s","pct":%s,"commit":"%s","message":"%s","error":"%s","startedAt":"%s","finishedAt":"%s"}\n' \
    "$(sanitize_json "$RUN_ID")" \
    "$(sanitize_json "$state")" \
    "$(sanitize_json "$phase")" \
    "$pct" \
    "$(sanitize_json "$NEW_HEAD")" \
    "$(sanitize_json "$message")" \
    "$(sanitize_json "$error")" \
    "$(sanitize_json "$STARTED_AT")" \
    "$(sanitize_json "$finished")" > "$tmp"
  mv "$tmp" "$PROGRESS_FILE"
  chmod 600 "$PROGRESS_FILE" 2>/dev/null || true
}

# On any failure after the old stack was stopped, restart the previous
# build so a broken update never leaves the user with no app at all.
start_stack() {
  # setsid: the new supervisor must survive this update unit exiting.
  # Under systemd-run (--collect), the unit's cgroup is cleaned up when
  # update.sh exits; a plain child sharing the cgroup gets SIGTERM with
  # it (measured 2026-12-09: stack came up, then died with the unit).
  # setsid puts run.sh in its own session/process group outside the cgroup.
  if command -v setsid >/dev/null 2>&1; then
    PLACE_ME_SKIP_BUILD=1 setsid nohup ./run.sh >> "$LOG" 2>&1 < /dev/null &
  else
    PLACE_ME_SKIP_BUILD=1 nohup ./run.sh >> "$LOG" 2>&1 < /dev/null &
  fi
  UPDATE_PID=$!
  echo "$UPDATE_PID" > "${DATA_DIR}/update-supervisor.pid"
  chmod 600 "${DATA_DIR}/update-supervisor.pid" 2>/dev/null || true
}

on_exit() {
  local code=$?
  if [[ "$FINISHED" -ne 1 ]]; then
    emit_progress "failed" "$PHASE" "$PCT" "Update failed" "exit ${code}" || true
  fi
  if [[ "$code" -ne 0 && "$STOPPED" -eq 1 && "$SUCCESS" -ne 1 ]]; then
    printf '\nUpdate failed; restarting the previous stack.\n' >&2
    start_stack || true
  fi
  return 0
}
trap on_exit EXIT

if command -v flock >/dev/null; then
  exec 9>"${DATA_DIR}/update.lock"
  flock -n 9 || { emit_progress "failed" "lock" "0" "Another update is already running" "busy"; exit 1; }
fi

command -v git >/dev/null || die "git not found"
[[ -d .git ]] || die "$ROOT is not a git checkout; update it however it was installed"

emit_progress "running" "check" "0.02" "Checking the checkout" ""
git fetch --prune --quiet
UPSTREAM="$(git rev-parse --abbrev-ref --symbolic-full-name '@{u}' 2>/dev/null || true)"
[[ -n "$UPSTREAM" ]] || die "this branch has no upstream; set one before updating"
BEHIND="$(git rev-list --left-right --count "HEAD...${UPSTREAM}" | awk '{print $2}')"
NEW_HEAD="$(git rev-parse --short HEAD)"

if [[ "$MODE" == "check" ]]; then
  emit_progress "done" "check" "1" "Check complete" ""
  FINISHED=1
  if [[ "$BEHIND" -gt 0 ]]; then
    say "$BEHIND commit(s) behind ${UPSTREAM}."
    exit 10
  fi
  say "Up to date with ${UPSTREAM}."
  exit 0
fi

if [[ "$BEHIND" -eq 0 && "${PLACE_ME_UPDATE_FROM_API:-0}" != "1" ]]; then
  emit_progress "done" "check" "1" "Already up to date" ""
  FINISHED=1
  say "Already up to date with ${UPSTREAM}."
  exit 0
fi

DIRTY="$(git status --porcelain --untracked-files=no)"
if [[ -n "$DIRTY" ]]; then
  printf 'Tracked files have local changes; refusing to pull.\n\n%s\n\n' "$DIRTY" >&2
  printf 'Commit or stash them, then rerun. Nothing was changed.\n' >&2
  exit 1
fi

# From here on the checkout may move. Remember where to put it back if a
# build or restart fails; the database backup above is never rolled back.
OLD_HEAD="$(git rev-parse HEAD)"
UPDATE_COMPLETE=0
on_update_exit() {
  local code=$?
  if [[ "$UPDATE_COMPLETE" != "1" && "$code" -ne 0 && -n "${OLD_HEAD:-}" ]]; then
    printf '\nUpdate failed; rolling back to %s.\n' "${OLD_HEAD:0:7}" >&2
    if bash "$ROOT/scripts/rollback-checkout.sh" "$ROOT" "$OLD_HEAD" >/dev/null 2>&1; then
      emit_progress "failed" "rollback" "0" "Rolled back to ${OLD_HEAD:0:7}" "the update failed"
    else
      printf 'Automatic rollback failed. Restore manually: git reset --hard %s\n' "$OLD_HEAD" >&2
    fi
  fi
}
trap on_update_exit EXIT

if [[ "$MODE" == "interactive" ]]; then
  say "$BEHIND commit(s) available from ${UPSTREAM}."
  read -r -p "Update now? The app will restart. [y/N] " answer
  [[ "$answer" == "y" || "$answer" == "Y" ]] || { FINISHED=1; say "Cancelled."; exit 0; }
fi

emit_progress "running" "backup" "0.10" "Backing up the database" ""
log "Backing up the database"
if [[ -f "$DB_PATH" ]]; then
  mkdir -p "${DATA_DIR}/backups"
  STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
  BACKUP="${DATA_DIR}/backups/place-me.db.${STAMP}.bak"
  if command -v sqlite3 >/dev/null; then
    sqlite3 "$DB_PATH" ".backup '${BACKUP}'"
  else
    cp "$DB_PATH" "$BACKUP"
  fi
  chmod 600 "$BACKUP" 2>/dev/null || true
  say "Backup: ${BACKUP}"
else
  say "No database yet; nothing to back up."
fi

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
    *) say "Skipping PID ${pid}; it is not a Place Me process."; return 0 ;;
  esac
  kill "$pid" 2>/dev/null || true
}

emit_progress "running" "stop" "0.18" "Stopping the running stack" ""
log "Stopping the running stack"
if [[ -f "$SUPERVISOR_FILE" ]]; then
  stop_pid "$(cat "$SUPERVISOR_FILE" 2>/dev/null || true)"
fi
if [[ -f "$PIDFILE" ]]; then
  while IFS= read -r pid; do
    stop_pid "$pid"
  done < "$PIDFILE"
fi
port_in_use() {  # port_in_use <port>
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
  if ! port_in_use "$BACKEND_PORT" && ! port_in_use "$FRONTEND_PORT"; then
    break
  fi
  sleep 0.25
done
rm -f "$SUPERVISOR_FILE" "$PIDFILE" "$PORTFILE"
STOPPED=1

PORTS="$("$ROOT/run.sh" --print-ports 2>/dev/null | tail -n 1 || true)"
if [[ "$PORTS" =~ ^backend=([0-9]+)[[:space:]]+frontend=([0-9]+)$ ]]; then
  BACKEND_PORT="${BASH_REMATCH[1]}"
  FRONTEND_PORT="${BASH_REMATCH[2]}"
  BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
fi
export PLACE_ME_PORT="$BACKEND_PORT"
export PORT="$FRONTEND_PORT"

emit_progress "running" "pull" "0.35" "Pulling the latest commits" ""
log "Pulling ${UPSTREAM}"
git pull --ff-only --quiet
NEW_HEAD="$(git rev-parse --short HEAD)"
say "Now at ${NEW_HEAD}."

if [[ ! -d node_modules ]] || ! git diff --quiet 'HEAD@{1}' HEAD -- package-lock.json 2>/dev/null; then
  emit_progress "running" "install" "0.45" "Installing frontend dependencies" ""
  log "Installing frontend dependencies (npm ci)"
  npm ci
fi

emit_progress "running" "build-backend" "0.60" "Building the backend" ""
log "Building the backend (cargo build --release)"
cargo build --release -p place-me-cli

emit_progress "running" "build-frontend" "0.80" "Building the frontend" ""
log "Building the frontend (npm run build)"
PLACE_ME_API_ORIGIN="http://${BACKEND_BIND}" npm run build

emit_progress "running" "restart" "0.92" "Restarting Place Me" ""
log "Starting the updated stack"
start_stack

read_ports() {
  if [[ -f "$PORTFILE" ]]; then
    . "$PORTFILE"
    BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
  fi
}

wait_for_stack() {
  for ((i = 0; i < 240; i++)); do
    # A supervisor that exited early will never serve anything; fail fast
    # instead of polling a dead port for two minutes.
    if ! kill -0 "$UPDATE_PID" 2>/dev/null; then
      printf 'the supervisor exited early; the stack did not come back\n' "$FRONTEND_PORT" >&2
      return 1
    fi
    read_ports
    if curl -fsS -o /dev/null --max-time 2 "http://${BACKEND_BIND}/health" 2>/dev/null &&
      curl -fsS -o /dev/null --max-time 2 "http://127.0.0.1:${FRONTEND_PORT}/" 2>/dev/null; then
      return 0
    fi
    sleep 0.5
  done
  printf 'the app did not become ready at http://127.0.0.1:%s/\n' "$FRONTEND_PORT" >&2
  return 1
}

if wait_for_stack; then
  SUCCESS=1
  FINISHED=1
  UPDATE_COMPLETE=1
  read_ports
  # NEW_HEAD was refreshed after the pull above; keep it for the report.
  emit_progress "done" "done" "1" "Place Me updated to ${NEW_HEAD}" ""
  printf '\nPlace Me updated to %s and running at http://127.0.0.1:%s\n' "$NEW_HEAD" "$FRONTEND_PORT"
  printf 'Log: %s\n' "$LOG"
else
  printf '\nThe update built, but the stack did not come back. See %s\n' "$LOG" >&2
  printf 'Your database backup is in %s/backups.\n' "$DATA_DIR" >&2
  exit 1
fi
