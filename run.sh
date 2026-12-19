#!/usr/bin/env bash
#
# run.sh — start Place Me from a fresh clone, with one command.
#
#   ./run.sh
#
# What it does, in order:
#   1. builds the Rust backend (release)
#   2. starts the backend on 127.0.0.1:4000, which creates and migrates its
#      SQLite database on first run
#   3. installs frontend dependencies if needed
#   4. builds the frontend
#   5. starts the frontend on 127.0.0.1:3000
#
# No mocks. The frontend talks to the real backend through the Next rewrite in
# next.config.ts, which proxies /api/* to PLACE_ME_API_ORIGIN.
#
# Configuration comes from the environment, optionally loaded from .env. Secrets
# are read from the environment only and are never echoed.
#
# Ports:
#   backend   127.0.0.1:4000   (must match PLACE_ME_API_ORIGIN / next.config.ts)
#   frontend  127.0.0.1:3000
#
# Ctrl-C stops both. If either dies, the other is stopped too, so a half-running
# stack is never left behind.
set -euo pipefail

cd "$(dirname "$0")"

PRINT_PORTS=0
[[ "${1:-}" == "--print-ports" ]] && PRINT_PORTS=1

SKIP_BUILD="${PLACE_ME_SKIP_BUILD:-0}"
DEFAULT_BACKEND_PORT=4000
DEFAULT_FRONTEND_PORT=3000

# `PYTHONPATH` is exported by some agent shells and breaks the Rust build's
# proc-macro/linking step with a pydantic_core mismatch. Never inherit it.
unset PYTHONPATH || true

log() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
die() { printf '\n\033[31mFATAL: %s\033[0m\n' "$*" >&2; exit 1; }
warn() { printf '\033[33m%s\033[0m\n' "$*" >&2; }

# ---------------------------------------------------------------- env
# .env.example is documentation with everything commented out, so it is a safe
# default. A real .env, if present, wins.
if [[ -f .env ]]; then
  log "Loading .env"
  set -a; . ./.env; set +a
elif [[ -f .env.example ]]; then
  log "No .env found; using .env.example defaults (all values optional)"
  set -a; . ./.env.example; set +a
fi

# Ports are resolved after .env so the values in .env actually win. If the
# requested port is busy, move to the next free one instead of failing; the
# frontend build below is re-checked against the final backend origin.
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

next_free_port() {  # next_free_port <start-port> <label>
  local port="$1" label="$2" i
  for ((i = 0; i < 100; i++)); do
    if ! port_in_use "$((port + i))"; then
      printf '%s' "$((port + i))"
      return 0
    fi
  done
  die "no free ${label} port in ${port}-$((port + 99))"
}

REQUESTED_BACKEND_PORT="${PLACE_ME_PORT:-${DEFAULT_BACKEND_PORT}}"
REQUESTED_FRONTEND_PORT="${PORT:-${DEFAULT_FRONTEND_PORT}}"
BACKEND_PORT="$(next_free_port "${REQUESTED_BACKEND_PORT}" backend)"
FRONTEND_PORT="$(next_free_port "${REQUESTED_FRONTEND_PORT}" frontend)"
while [[ "${FRONTEND_PORT}" == "${BACKEND_PORT}" ]]; do
  FRONTEND_PORT="$(next_free_port "$((FRONTEND_PORT + 1))" frontend)"
done
BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
export PLACE_ME_PORT="${BACKEND_PORT}"
export PORT="${FRONTEND_PORT}"
if [[ "${PRINT_PORTS}" == "1" ]]; then
  printf 'backend=%s frontend=%s\n' "${BACKEND_PORT}" "${FRONTEND_PORT}"
  exit 0
fi
if [[ "${BACKEND_PORT}" != "${REQUESTED_BACKEND_PORT}" ]]; then
  warn "Backend port ${REQUESTED_BACKEND_PORT} is busy; using ${BACKEND_PORT}"
fi
if [[ "${FRONTEND_PORT}" != "${REQUESTED_FRONTEND_PORT}" ]]; then
  warn "Frontend port ${REQUESTED_FRONTEND_PORT} is busy; using ${FRONTEND_PORT}"
fi

# The frontend resolves the backend through this. Set it here rather than relying
# on next.config.ts's default so the two can never drift apart silently.
#
# IT MUST BE EXPORTED BEFORE `npm run build`, which is why it lives here rather
# than next to `npm run start`. next.config.ts is evaluated during the build, so the
# whole rewrite table is frozen into the output: a variable exported only at start
# time is silently ignored and the frontend proxies to whatever origin was baked in
# at build time. Measured: a build made without the variable, then started with
# it pointing at :4001, still proxied to :4000.
export PLACE_ME_API_ORIGIN="http://${BACKEND_BIND}"
# The shipped frontend has no mock transport. Keep any inherited switch off.
unset NEXT_PUBLIC_PLACE_ME_MOCK || true

# PID files are how `update.sh` stops exactly the processes this script started,
# never a process it found by name. The data directory survives updates.
DATA_DIR="${PLACE_ME_DATA_DIR:-${HOME}/.local/share/place-me}"
PIDFILE="${PLACE_ME_PIDFILE:-${DATA_DIR}/run.pids}"
SUPERVISOR_FILE="${DATA_DIR}/run.pid"
PORTFILE="${DATA_DIR}/run.ports"
mkdir -p "${DATA_DIR}"
: > "${PIDFILE}"
chmod 600 "${PIDFILE}" 2>/dev/null || true
printf '%s\n' "$$" > "${SUPERVISOR_FILE}"
chmod 600 "${SUPERVISOR_FILE}" 2>/dev/null || true
printf 'BACKEND_PORT=%s\nFRONTEND_PORT=%s\n' "${BACKEND_PORT}" "${FRONTEND_PORT}" > "${PORTFILE}"
chmod 600 "${PORTFILE}" 2>/dev/null || true

record_pid() {
  printf '%s\n' "$1" >> "${PIDFILE}"
}

PIDS=()
cleanup() {
  log "Stopping"
  for pid in "${PIDS[@]:-}"; do
    [[ -n "${pid}" ]] && kill "${pid}" 2>/dev/null || true
  done
  wait 2>/dev/null || true
  if [[ -f "${SUPERVISOR_FILE}" ]] && [[ "$(cat "${SUPERVISOR_FILE}" 2>/dev/null)" == "$$" ]]; then
    rm -f "${SUPERVISOR_FILE}" "${PIDFILE}" "${PORTFILE}"
  fi
}
trap cleanup EXIT INT TERM

# ---------------------------------------------------------------- preflight
# Prebuilt frontend bundle (extracted by install.sh into .next-standalone):
# used only when there is no fresh source build. A source .next/BUILD_ID
# always wins, so update.sh's rebuild can never be shadowed by a stale
# bundle from an earlier install.
FRONTEND_BUNDLE=""
if [[ -f .next-standalone/server.js && ! -f .next/BUILD_ID ]]; then
  FRONTEND_BUNDLE=1
fi
command -v node >/dev/null || die "node not found. Install Node.js 20+ (or run install.sh, which provides a portable Node)."
if [[ "${SKIP_BUILD}" != "1" ]]; then
  command -v cargo >/dev/null || die "cargo not found. Install Rust: https://rustup.rs"
  command -v npm  >/dev/null || die "npm not found. Install Node.js 20+."
fi

require_free_port() {  # require_free_port <port> <label>
  local port="$1" label="$2"
  # A stale server on the port makes this run lie: `wait_for` would see the OLD
  # process answer / and print the success banner, and only then would `next start`
  # fail with EADDRINUSE. That happened, and the banner was a false positive.
  if command -v ss >/dev/null && ss -ltn 2>/dev/null | grep -qE "[:.]${port}[[:space:]]"; then
    printf '\n\033[31mFATAL: %s port %s is already in use.\033[0m\n' "${label}" "${port}" >&2
    ss -ltnp 2>/dev/null | grep -E "[:.]${port}[[:space:]]" >&2 || true
    printf 'Stop it first, or set %s to a free port.\n\n' \
      "$( [ "${label}" = frontend ] && echo PORT || echo PLACE_ME_PORT )" >&2
    exit 1
  fi
}

wait_for() {  # wait_for <url> <label> <tries>
  local url="$1" label="$2" tries="${3:-60}"
  for ((i = 0; i < tries; i++)); do
    if curl -fsS -o /dev/null --max-time 2 "${url}" 2>/dev/null; then
      return 0
    fi
    sleep 0.5
  done
  printf '\n\033[31m%s did not become ready at %s\033[0m\n' "${label}" "${url}" >&2
  return 1
}

# Both ports must be free BEFORE anything starts. Checking here rather than after
# the build saves several minutes of compiling before the same failure.
require_free_port "${BACKEND_PORT}" backend
require_free_port "${FRONTEND_PORT}" frontend

# ---------------------------------------------------------------- backend
if [[ "${SKIP_BUILD}" == "1" ]]; then
  [[ -x ./target/release/place-me ]] || die "PLACE_ME_SKIP_BUILD=1 but the release binary is missing"
  log "Using the existing backend build"
else
  log "Building the backend (cargo build --release)"
  cargo build --release -p place-me-cli
fi

log "Starting the backend on ${BACKEND_BIND}"
# --bind wins over PLACE_ME_PORT. There is no `migrate` subcommand on purpose:
# Db::open creates and migrates the database file on first use.
./target/release/place-me --bind "${BACKEND_BIND}" start &
BACKEND_PID=$!
PIDS+=("${BACKEND_PID}")
record_pid "${BACKEND_PID}"

log "Waiting for the backend to be ready"
wait_for "http://${BACKEND_BIND}/health" "the backend" 120 \
  || die "the backend did not answer /health. Its output is above."

# ---------------------------------------------------------------- frontend
if [[ -z "${FRONTEND_BUNDLE}" && ! -d node_modules ]]; then
  log "Installing frontend dependencies (npm ci)"
  npm ci
fi

if [[ "${SKIP_BUILD}" == "1" ]]; then
  # middleware.ts rewrites /api/* to PLACE_ME_API_ORIGIN (exported above from
  # the resolved backend bind) at request time, so an existing build made for
  # another port still targets this backend — no rebuild needed. The
  # build-time rewrite in next.config.ts is only the fallback when the
  # runtime variable is unset.
  if [[ -n "${FRONTEND_BUNDLE}" ]]; then
    log "Using the prebuilt frontend bundle (.next-standalone)"
  elif [[ -f .next/BUILD_ID ]]; then
    log "Using the existing frontend build"
  else
    die "PLACE_ME_SKIP_BUILD=1 but neither a frontend build (.next/BUILD_ID) nor a prebuilt bundle (.next-standalone/server.js) is present"
  fi
else
  log "Building the frontend (npm run build)"
  # The build script runs the no-mock gate, so a successful build cannot ship
  # fixture data. Browser and API checks are separate (`npm run check:smoke`).
  npm run build
fi

log "Starting the frontend on 127.0.0.1:${FRONTEND_PORT}"
# `-H 127.0.0.1` is pinned explicitly: without a hostname flag Next's bind
# depends on the version's default, and an unpinned listener is how the UI
# ends up reachable from the LAN while the backend stays loopback-only.
if [[ -n "${FRONTEND_BUNDLE}" ]]; then
  # Standalone bundle: HOSTNAME is the server.js equivalent of -H.
  PORT="${FRONTEND_PORT}" HOSTNAME=127.0.0.1 node .next-standalone/server.js &
else
  PORT="${FRONTEND_PORT}" ./node_modules/.bin/next start -H 127.0.0.1 &
fi
FRONTEND_PID=$!
PIDS+=("${FRONTEND_PID}")
record_pid "${FRONTEND_PID}"

log "Waiting for the frontend to be ready"
wait_for "http://127.0.0.1:${FRONTEND_PORT}/" "the frontend" 120 \
  || die "the frontend did not answer /. Its output is above."

# If install.sh left a pending popup URL, open it now that the frontend answers.
POPUP_FILE="${DATA_DIR}/install-popup.url"
if [[ -f "${POPUP_FILE}" ]]; then
  POPUP_URL="$(cat "${POPUP_FILE}" 2>/dev/null || true)"
  rm -f "${POPUP_FILE}" 2>/dev/null || true
  if [[ -n "${POPUP_URL}" ]] && { [[ -n "${DISPLAY:-}" ]] || [[ -n "${WAYLAND_DISPLAY:-}" ]]; }; then
    for CHROME in google-chrome google-chrome-stable chromium chromium-browser brave-browser microsoft-edge; do
      if command -v "$CHROME" >/dev/null 2>&1; then
        nohup "$CHROME" --app="$POPUP_URL" >/dev/null 2>&1 &
        break
      fi
    done
    if ! command -v google-chrome >/dev/null 2>&1 && ! command -v google-chrome-stable >/dev/null 2>&1 && ! command -v chromium >/dev/null 2>&1 && ! command -v chromium-browser >/dev/null 2>&1 && ! command -v brave-browser >/dev/null 2>&1 && ! command -v microsoft-edge >/dev/null 2>&1; then
      if command -v xdg-open >/dev/null 2>&1; then
        nohup xdg-open "$POPUP_URL" >/dev/null 2>&1 &
      elif command -v open >/dev/null 2>&1; then
        nohup open "$POPUP_URL" >/dev/null 2>&1 &
      fi
    fi
  elif [[ -n "${POPUP_URL}" ]]; then
    log "Install popup: ${POPUP_URL}"
  fi
fi

cat <<EOF

  Place Me is running.

    frontend   http://127.0.0.1:${FRONTEND_PORT}
    backend    http://${BACKEND_BIND}
    health     http://${BACKEND_BIND}/health

  Press Ctrl-C to stop both.

EOF

# Stay up until interrupted; if either child exits, take the other down with it.
while [[ "$(jobs -pr | wc -l)" -ge 2 ]]; do
  sleep 1
done
