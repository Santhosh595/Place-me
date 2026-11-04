#!/usr/bin/env bash
#
# install.sh — install and start Career OS from a checkout.
#
#   ./install.sh
#
# Clone it first if needed:
#   git clone https://github.com/Santhosh595/career-os.git ~/career-os
# What it does: installs Node dependencies, builds the Rust backend and the
# Next.js frontend, then starts both. It never seeds demo data and never
# deletes the data directory. When run outside a checkout it can clone to
# CAREER_OS_DIR (default ~/career-os).
#
# Prerequisites: git, Rust (cargo), Node.js 20+ and npm. If one is missing this
# script stops and prints the install command; it does not silently install
# system packages.
#
# Options:
#   --foreground     start in this terminal instead of detaching
#   --no-start       install and build only
set -euo pipefail

REPO_URL="${CAREER_OS_REPO_URL:-https://github.com/Santhosh595/career-os.git}"
BRANCH="${CAREER_OS_BRANCH:-main}"
FOREGROUND=0
NO_START=0
for arg in "$@"; do
  case "$arg" in
    --foreground) FOREGROUND=1 ;;
    --no-start) NO_START=1 ;;
    -h|--help)
      sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) printf 'unknown option: %s\n' "$arg" >&2; exit 2 ;;
  esac
done

log() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
die() { printf '\n\033[31mFATAL: %s\033[0m\n' "$*" >&2; exit 1; }

need() {
  command -v "$1" >/dev/null || die "$2"
}

need git "git is required. Install it with your package manager, then rerun."
need cargo "Rust is required. Install it with: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
need npm "Node.js 20+ and npm are required. Install Node from https://nodejs.org or your package manager."
node -e 'process.exit(Number(process.versions.node.split(".")[0]) >= 20 ? 0 : 1)' \
  || die "Node.js 20+ is required (found $(node --version))."

# If this script is running from a checkout, use it. Otherwise clone to
# CAREER_OS_DIR (default ~/career-os).
SCRIPT_DIR=""
if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fi
if [[ -n "$SCRIPT_DIR" && -f "$SCRIPT_DIR/Cargo.toml" && -f "$SCRIPT_DIR/package.json" ]]; then
  ROOT="$SCRIPT_DIR"
  log "Using this checkout: $ROOT"
else
  ROOT="${CAREER_OS_DIR:-$HOME/career-os}"
  if [[ -d "$ROOT/.git" ]]; then
    log "Updating the existing checkout at $ROOT"
    git -C "$ROOT" fetch --prune --quiet
    git -C "$ROOT" pull --ff-only --quiet
  elif [[ -e "$ROOT" ]]; then
    die "$ROOT exists but is not a git checkout. Move it aside or set CAREER_OS_DIR."
  else
    log "Cloning Career OS into $ROOT"
    git clone --branch "$BRANCH" "$REPO_URL" "$ROOT"
  fi
fi
cd "$ROOT"
unset PYTHONPATH || true

DATA_DIR="${CAREER_OS_DATA_DIR:-${HOME}/.local/share/career-os}"
BACKEND_PORT="${CAREER_OS_PORT:-4000}"
FRONTEND_PORT="${PORT:-3000}"
BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
mkdir -p "$DATA_DIR"
chmod 700 "$DATA_DIR" 2>/dev/null || true

log "Installing frontend dependencies (npm ci)"
npm ci

log "Building the backend (cargo build --release)"
cargo build --release -p career-os-cli

log "Building the frontend (npm run build)"
CAREER_OS_API_ORIGIN="http://${BACKEND_BIND}" npm run build

# Make the wrapper available when ~/.local/bin is on PATH.
BIN_DIR="${HOME}/.local/bin"
mkdir -p "$BIN_DIR"
ln -sf "$ROOT/bin/career-os" "$BIN_DIR/career-os"
case ":${PATH}:" in
  *":${BIN_DIR}:"*) ;;
  *) printf '\nAdd %s to PATH to use `career-os` from anywhere.\n' "$BIN_DIR" ;;
esac

if [[ -n "${DISPLAY:-}" && -x "$ROOT/scripts/install-desktop.sh" ]]; then
  log "Installing the desktop launcher"
  "$ROOT/scripts/install-desktop.sh" >/dev/null
fi

if [[ "$NO_START" == "1" ]]; then
  printf '\nInstalled and built. Start it with: %s/run.sh\n' "$ROOT"
  exit 0
fi

if curl -fsS -o /dev/null --max-time 2 "http://${BACKEND_BIND}/health" 2>/dev/null; then
  printf '\nCareer OS is already running at http://127.0.0.1:%s\n' "$FRONTEND_PORT"
  exit 0
fi

if [[ "$FOREGROUND" == "1" || -t 0 ]]; then
  log "Starting Career OS in this terminal"
  exec ./run.sh
fi

log "Starting Career OS in the background"
CAREER_OS_SKIP_BUILD=1 nohup ./run.sh >> "${DATA_DIR}/run.log" 2>&1 &
echo "$!" > "${DATA_DIR}/install-supervisor.pid"
chmod 600 "${DATA_DIR}/install-supervisor.pid" 2>/dev/null || true

wait_for() {
  local url="$1" label="$2"
  for _ in $(seq 1 240); do
    if curl -fsS -o /dev/null --max-time 2 "$url" 2>/dev/null; then return 0; fi
    sleep 0.5
  done
  printf '%s did not become ready at %s\n' "$label" "$url" >&2
  return 1
}

if wait_for "http://${BACKEND_BIND}/health" backend && wait_for "http://127.0.0.1:${FRONTEND_PORT}/" frontend; then
  cat <<EOF

  Career OS is installed and running.

    app       http://127.0.0.1:${FRONTEND_PORT}
    data      ${DATA_DIR}
    logs      ${DATA_DIR}/run.log
    command   career-os status | career-os update | career-os stop

  The first run starts empty. Everything you create stays in the data directory
  and is preserved by updates.

EOF
else
  printf '\nThe build finished but the stack did not start. See %s/run.log\n' "$DATA_DIR" >&2
  exit 1
fi
