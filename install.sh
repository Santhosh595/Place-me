#!/usr/bin/env bash
#
# install.sh - one-line installer for Place Me.
#
#   curl -fsSL https://raw.githubusercontent.com/Santhosh595/place-me/main/install.sh | bash
#
# It installs the missing toolchain, clones or updates ~/place-me, builds both
# halves, installs a desktop launcher, starts the app, and opens it.
set -euo pipefail

REPO_URL="${PLACE_ME_REPO_URL:-https://github.com/Santhosh595/place-me.git}"
BRANCH="${PLACE_ME_BRANCH:-main}"
ROOT="${PLACE_ME_DIR:-$HOME/place-me}"
TOOLCHAIN="${PLACE_ME_TOOLCHAIN_DIR:-$HOME/.local/share/place-me/toolchain}"
DATA_DIR="${PLACE_ME_DATA_DIR:-$HOME/.local/share/place-me}"
BACKEND_PORT="${PLACE_ME_PORT:-4000}"
FRONTEND_PORT="${PORT:-3000}"
BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
APP_URL="http://127.0.0.1:${FRONTEND_PORT}"
FOREGROUND=0
NO_START=0
NO_OPEN=0

for arg in "$@"; do
  case "$arg" in
    --foreground) FOREGROUND=1 ;;
    --no-start) NO_START=1 ;;
    --no-open) NO_OPEN=1 ;;
    -h|--help)
      printf '%s\n' "Usage: install.sh [--foreground] [--no-start] [--no-open]"
      exit 0
      ;;
    *) printf 'unknown option: %s\n' "$arg" >&2; exit 2 ;;
  esac
done

log() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
warn() { printf '\033[33m%s\033[0m\n' "$*" >&2; }
die() { printf '\n\033[31mFATAL: %s\033[0m\n' "$*" >&2; exit 1; }

as_root() {
  if [ "$(id -u)" -eq 0 ]; then
    "$@"
  elif command -v sudo >/dev/null 2>&1; then
    sudo "$@"
  else
    die "root access is required to install $1, and sudo is not available"
  fi
}

command -v curl >/dev/null 2>&1 || die "curl is required to bootstrap the installer"

install_git() {
  command -v git >/dev/null 2>&1 && return 0
  log "Installing git"
  if command -v apt-get >/dev/null 2>&1; then
    as_root apt-get update -qq
    as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y git ca-certificates
  elif command -v dnf >/dev/null 2>&1; then
    as_root dnf install -y git ca-certificates
  elif command -v pacman >/dev/null 2>&1; then
    as_root pacman -Sy --noconfirm git ca-certificates
  elif command -v zypper >/dev/null 2>&1; then
    as_root zypper --non-interactive install git ca-certificates
  elif command -v apk >/dev/null 2>&1; then
    as_root apk add --no-cache git ca-certificates
  else
    die "git is required but no supported package manager was found"
  fi
}

install_node() {
  if command -v node >/dev/null 2>&1 && command -v npm >/dev/null 2>&1; then
    local major
    major="$(node -p 'process.versions.node.split(".")[0]')"
    if [ "$major" -ge 20 ]; then return 0; fi
  fi
  log "Installing portable Node.js 22"
  local arch suffix file sum base tmp
  case "$(uname -m)" in
    x86_64|amd64) arch="linux-x64" ;;
    aarch64|arm64) arch="linux-arm64" ;;
    *) die "unsupported CPU architecture: $(uname -m)" ;;
  esac
  suffix="linux-${arch#linux-}.tar.xz"
  file="$(curl -fsSL "https://nodejs.org/dist/latest-v22.x/SHASUMS256.txt" | awk -v s="$suffix" '$2 ~ s {print $2; exit}')"
  [ -n "$file" ] || die "could not find a Node.js 22 build for $arch"
  sum="$(curl -fsSL "https://nodejs.org/dist/latest-v22.x/SHASUMS256.txt" | awk -v f="$file" '$2 == f {print $1; exit}')"
  base="$TOOLCHAIN/node"
  tmp="$(mktemp -d)"
  curl -fsSL "https://nodejs.org/dist/latest-v22.x/$file" -o "$tmp/$file"
  printf '%s  %s\n' "$sum" "$tmp/$file" | sha256sum -c - >/dev/null
  tar -xJf "$tmp/$file" -C "$tmp"
  rm -rf "$base"
  mkdir -p "$TOOLCHAIN"
  mv "$tmp/${file%.tar.xz}" "$base"
  rm -rf "$tmp"
  export PATH="$base/bin:$PATH"
  hash -r
}

install_rust() {
  command -v cargo >/dev/null 2>&1 && return 0
  log "Installing Rust"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
}

open_app() {
  [ "$NO_OPEN" = "1" ] && return 0
  [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ] || return 0
  local url="$1"
  local chrome
  for chrome in google-chrome google-chrome-stable chromium chromium-browser brave-browser microsoft-edge; do
    if command -v "$chrome" >/dev/null 2>&1; then
      nohup "$chrome" --app="$url" >/dev/null 2>&1 &
      return 0
    fi
  done
  if command -v xdg-open >/dev/null 2>&1; then
    nohup xdg-open "$url" >/dev/null 2>&1 &
  fi
}

open_install_popup() {
  # The frontend is only running after the build, so the popup page is served
  # by the local Next server. Before it is up, keep the terminal as the source
  # of truth and open the popup once the server answers.
  local popup_url="${APP_URL}/download?stage=$1"
  if curl -fsS -o /dev/null --max-time 2 "$popup_url" 2>/dev/null; then
    open_app "$popup_url"
  else
    # Server not up yet; open the popup after it becomes ready in run.sh.
    printf '%s' "$popup_url" >"${DATA_DIR:-$HOME/.local/share/place-me}/install-popup.url" 2>/dev/null || true
  fi
}

wait_for() {
  local url="$1" label="$2"
  for _ in $(seq 1 240); do
    curl -fsS -o /dev/null --max-time 2 "$url" 2>/dev/null && return 0
    sleep 0.5
  done
  warn "$label did not become ready at $url"
  return 1
}

install_git
open_install_popup 0
install_node
open_install_popup 1
install_rust
open_install_popup 2

open_install_popup 2

if [ -d "$ROOT/.git" ]; then
  log "Updating $ROOT"
  git -C "$ROOT" fetch --prune --quiet origin
  git -C "$ROOT" pull --ff-only --quiet || die "could not fast-forward $ROOT; move local changes aside and rerun"
elif [ -e "$ROOT" ]; then
  die "$ROOT exists but is not a git checkout; move it aside or set PLACE_ME_DIR"
else
  log "Cloning Place Me into $ROOT"
  git clone --branch "$BRANCH" "$REPO_URL" "$ROOT"
fi
open_install_popup 3

cd "$ROOT"
unset PYTHONPATH || true
mkdir -p "$DATA_DIR"
chmod 700 "$DATA_DIR" 2>/dev/null || true

log "Installing frontend dependencies"
open_install_popup 3.5
npm ci

log "Building the backend"
open_install_popup 4
cargo build --release -p place-me-cli

log "Building the frontend"
open_install_popup 4.5
PLACE_ME_API_ORIGIN="http://${BACKEND_BIND}" npm run build

mkdir -p "$HOME/.local/bin"
ln -sf "$ROOT/bin/place-me" "$HOME/.local/bin/place-me"
chmod +x "$ROOT/bin/place-me" "$ROOT/run.sh" "$ROOT/update.sh" 2>/dev/null || true

if [ -n "${DISPLAY:-}" ] && [ -x "$ROOT/scripts/install-desktop.sh" ]; then
  log "Installing the desktop launcher"
  "$ROOT/scripts/install-desktop.sh" >/dev/null 2>&1 || warn "the desktop launcher could not be installed"
fi

if [ "$NO_START" = "1" ]; then
  printf '\nInstalled. Start it with: %s/run.sh\n' "$ROOT"
  exit 0
fi

if curl -fsS -o /dev/null --max-time 2 "http://${BACKEND_BIND}/health" 2>/dev/null; then
  printf '\nPlace Me is already running at %s\n' "$APP_URL"
  open_app
  exit 0
fi

if [ "$FOREGROUND" = "1" ]; then
  log "Starting Place Me in this terminal"
  exec ./run.sh
fi

log "Starting Place Me"
open_install_popup 5
PLACE_ME_SKIP_BUILD=1 nohup ./run.sh >>"${DATA_DIR}/run.log" 2>&1 &
printf '%s\n' "$!" >"${DATA_DIR}/install-supervisor.pid"
chmod 600 "${DATA_DIR}/install-supervisor.pid" 2>/dev/null || true
open_install_popup 5.5

if wait_for "http://${BACKEND_BIND}/health" backend && wait_for "${APP_URL}/" frontend; then
  open_install_popup 6
  cat <<EOF

  Place Me is installed and running.

    app       ${APP_URL}
    data      ${DATA_DIR}
    logs      ${DATA_DIR}/run.log
    command   place-me status | place-me update | place-me stop

  The first run starts empty. Everything you create stays in the data directory.

EOF
  open_app
else
  printf '\nThe build finished but the app did not start. See %s/run.log\n' "$DATA_DIR" >&2
  exit 1
fi
