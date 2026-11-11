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

command -v git >/dev/null || die "git not found"
[[ -d .git ]] || die "$ROOT is not a git checkout; update it however it was installed"

git fetch --prune --quiet
UPSTREAM="$(git rev-parse --abbrev-ref --symbolic-full-name '@{u}' 2>/dev/null || true)"
[[ -n "$UPSTREAM" ]] || die "this branch has no upstream; set one before updating"
BEHIND="$(git rev-list --left-right --count "HEAD...${UPSTREAM}" | awk '{print $2}')"

if [[ "$MODE" == "check" ]]; then
  if [[ "$BEHIND" -gt 0 ]]; then
    say "$BEHIND commit(s) behind ${UPSTREAM}."
    exit 10
  fi
  say "Up to date with ${UPSTREAM}."
  exit 0
fi

if [[ "$BEHIND" -eq 0 ]]; then
  say "Already up to date with ${UPSTREAM}."
  exit 0
fi

DIRTY="$(git status --porcelain --untracked-files=no)"
if [[ -n "$DIRTY" ]]; then
  printf 'Tracked files have local changes; refusing to pull.\n\n%s\n\n' "$DIRTY" >&2
  printf 'Commit or stash them, then rerun. Nothing was changed.\n' >&2
  exit 1
fi

if [[ "$MODE" == "interactive" ]]; then
  say "$BEHIND commit(s) available from ${UPSTREAM}."
  read -r -p "Update now? The app will restart. [y/N] " answer
  [[ "$answer" == "y" || "$answer" == "Y" ]] || { say "Cancelled."; exit 0; }
fi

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

PORTS="$("$ROOT/run.sh" --print-ports 2>/dev/null | tail -n 1 || true)"
if [[ "$PORTS" =~ ^backend=([0-9]+)[[:space:]]+frontend=([0-9]+)$ ]]; then
  BACKEND_PORT="${BASH_REMATCH[1]}"
  FRONTEND_PORT="${BASH_REMATCH[2]}"
  BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
fi
export PLACE_ME_PORT="$BACKEND_PORT"
export PORT="$FRONTEND_PORT"

log "Pulling ${UPSTREAM}"
git pull --ff-only --quiet
NEW_HEAD="$(git rev-parse --short HEAD)"
say "Now at ${NEW_HEAD}."

if [[ ! -d node_modules ]] || ! git diff --quiet 'HEAD@{1}' HEAD -- package-lock.json 2>/dev/null; then
  log "Installing frontend dependencies (npm ci)"
  npm ci
fi

log "Building the backend (cargo build --release)"
cargo build --release -p place-me-cli

log "Building the frontend (npm run build)"
PLACE_ME_API_ORIGIN="http://${BACKEND_BIND}" npm run build

log "Starting the updated stack"
PLACE_ME_SKIP_BUILD=1 nohup ./run.sh >> "$LOG" 2>&1 &
echo "$!" > "${DATA_DIR}/update-supervisor.pid"
chmod 600 "${DATA_DIR}/update-supervisor.pid" 2>/dev/null || true

read_ports() {
  if [[ -f "$PORTFILE" ]]; then
    . "$PORTFILE"
    BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
  fi
}

wait_for_stack() {
  for ((i = 0; i < 240; i++)); do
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
  read_ports
  printf '\nPlace Me updated to %s and running at http://127.0.0.1:%s\n' "$NEW_HEAD" "$FRONTEND_PORT"
  printf 'Log: %s\n' "$LOG"
else
  printf '\nThe update built, but the stack did not come back. See %s\n' "$LOG" >&2
  printf 'Your database backup is in %s/backups.\n' "$DATA_DIR" >&2
  exit 1
fi
