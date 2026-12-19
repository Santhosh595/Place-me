#!/usr/bin/env bash
#
# install.sh - one-line installer for Place Me.
#
#   curl -fsSL https://raw.githubusercontent.com/Santhosh595/place-me/main/install.sh | bash
#   Pin a release with PLACE_ME_REF=v0.1.1 (default: latest release tag).
#   When the ref is a release tag, the matching prebuilt backend binary is
#   downloaded and checksum-verified first (see try_download_binary); the
#   Rust toolchain + C build tools are only installed when no verified
#   binary is available. PLACE_ME_NO_BINARY=1 forces building from source.
#
# It installs the missing toolchain, clones or updates ~/place-me, builds both
# halves, installs a desktop launcher, starts the app, and opens it.
set -euo pipefail

REPO_URL="${PLACE_ME_REPO_URL:-https://github.com/Santhosh595/place-me.git}"
BRANCH="${PLACE_ME_BRANCH:-main}"
# PLACE_ME_REF pins the checkout to a tag/commit (default: latest release tag).
REF="${PLACE_ME_REF:-}"
ROOT="${PLACE_ME_DIR:-$HOME/place-me}"
TOOLCHAIN="${PLACE_ME_TOOLCHAIN_DIR:-$HOME/.local/share/place-me/toolchain}"
DATA_DIR="${PLACE_ME_DATA_DIR:-$HOME/.local/share/place-me}"
BACKEND_PORT="${PLACE_ME_PORT:-4000}"
FRONTEND_PORT="${PORT:-3000}"
BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
APP_URL="http://127.0.0.1:${FRONTEND_PORT}"
export PLACE_ME_DATA_DIR="$DATA_DIR"
FOREGROUND=0
NO_START=0
NO_OPEN=0
# Staged prebuilt backend binary (set by try_download_binary); empty = build from source.
BACKEND_BINARY=""
# Staged prebuilt frontend bundle tarball (set by try_download_frontend); empty = build from source.
FRONTEND_BUNDLE_TGZ=""
# Measured download throughput (bytes/sec), published to the progress page so
# its ETA follows the user's connection instead of a fixed guess.
NETWORK_BPS="0"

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

bps_from_stats() {
  # curl reports the bytes it actually transferred and the wall time, so this
  # stays correct even when a file's size changes between releases.
  local stats="$1" size secs
  size="${stats%% *}"
  secs="${stats##* }"
  if [[ "$size" =~ ^[0-9]+$ ]] && [[ "$secs" =~ ^[0-9]+([.][0-9]+)?$ ]]; then
    awk -v s="$size" -v t="$secs" 'BEGIN { if (t > 0.02) printf "%.0f", s / t; else print 0 }' 2>/dev/null || printf '0'
  else
    printf '0'
  fi
}

probe_network_speed() {
  # Cheap first sample taken before the progress page opens. Time-boxed and
  # non-fatal: offline machines get 0 and the page falls back to the rate it
  # observes from install.sh's own emits. The Node.js download below replaces
  # it with a much more accurate reading of a real, large transfer.
  local probe
  probe="$(curl -fsSL -o /dev/null -w '%{size_download} %{time_total}' --max-time 3 \
    "https://nodejs.org/dist/latest-v22.x/SHASUMS256.txt" 2>/dev/null || true)"
  bps_from_stats "$probe"
}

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
  elif [ "$(uname -s)" = "Darwin" ]; then
    die "git is required; install Xcode Command Line Tools first: xcode-select --install"
  else
    die "git is required but no supported package manager was found"
  fi
}

install_build_tools() {
  case "$(uname -s)" in
    Linux) ;;
    Darwin)
      command -v cc >/dev/null 2>&1 || die "install Xcode Command Line Tools first: xcode-select --install"
      return 0
      ;;
    *) return 0 ;;
  esac
  if command -v cc >/dev/null 2>&1 || command -v gcc >/dev/null 2>&1; then
    return 0
  fi
  log "Installing C build tools"
  if command -v apt-get >/dev/null 2>&1; then
    as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y build-essential
  elif command -v dnf >/dev/null 2>&1; then
    as_root dnf install -y gcc gcc-c++ make
  elif command -v pacman >/dev/null 2>&1; then
    as_root pacman -Sy --noconfirm gcc make
  elif command -v zypper >/dev/null 2>&1; then
    as_root zypper --non-interactive install gcc gcc-c++ make
  elif command -v apk >/dev/null 2>&1; then
    as_root apk add --no-cache build-base
  else
    die "a C compiler is required to build Place Me, but no supported package manager was found"
  fi
}

install_xz() {
  # `tar -xJf` for the portable Node download needs xz on Linux (macOS
  # bsdtar handles .xz via libarchive, so this is a no-op there).
  command -v xz >/dev/null 2>&1 && return 0
  case "$(uname -s)" in
    Darwin) die "xz is required to unpack Node.js; install it with: brew install xz" ;;
    Linux) ;;
    *) return 0 ;;
  esac
  log "Installing xz-utils"
  if command -v apt-get >/dev/null 2>&1; then
    as_root apt-get update -qq
    as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y xz-utils
  elif command -v dnf >/dev/null 2>&1; then
    as_root dnf install -y xz
  elif command -v pacman >/dev/null 2>&1; then
    as_root pacman -Sy --noconfirm xz
  elif command -v zypper >/dev/null 2>&1; then
    as_root zypper --non-interactive install xz
  elif command -v apk >/dev/null 2>&1; then
    as_root apk add --no-cache xz
  else
    die "xz is required to unpack Node.js, but no supported package manager was found"
  fi
}

install_node() {
  if command -v node >/dev/null 2>&1 && command -v npm >/dev/null 2>&1; then
    local major
    major="$(node -p 'process.versions.node.split(".")[0]' 2>/dev/null || true)"
    if [[ "$major" =~ ^[0-9]+$ ]] && [ "$major" -ge 20 ]; then return 0; fi
  fi
  install_xz
  log "Installing portable Node.js 22"
  local os arch suffix file sum base tmp
  case "$(uname -s)" in
    Linux) os="linux" ;;
    Darwin) os="darwin" ;;
    *) die "unsupported operating system: $(uname -s)" ;;
  esac
  case "$(uname -m)" in
    x86_64|amd64) arch="${os}-x64" ;;
    aarch64|arm64) arch="${os}-arm64" ;;
    *) die "unsupported CPU architecture: $(uname -m)" ;;
  esac
  suffix="${arch}.tar.xz"
  file="$(curl -fsSL "https://nodejs.org/dist/latest-v22.x/SHASUMS256.txt" | awk -v s="$suffix" '$2 ~ s {print $2; exit}')"
  [ -n "$file" ] || die "could not find a Node.js 22 build for $arch"
  sum="$(curl -fsSL "https://nodejs.org/dist/latest-v22.x/SHASUMS256.txt" | awk -v f="$file" '$2 == f {print $1; exit}')"
  base="$TOOLCHAIN/node"
  tmp="$(mktemp -d)"
  local dl_stats measured
  dl_stats="$(curl -fsSL -o "$tmp/$file" -w '%{size_download} %{time_total}' "https://nodejs.org/dist/latest-v22.x/$file")"
  measured="$(bps_from_stats "$dl_stats")"
  if [[ "$measured" =~ ^[0-9]+$ ]] && [ "$measured" -gt 0 ]; then
    NETWORK_BPS="$measured"
  fi
  if command -v sha256sum >/dev/null 2>&1; then
    printf '%s  %s\n' "$sum" "$tmp/$file" | sha256sum -c - >/dev/null
  elif command -v shasum >/dev/null 2>&1; then
    printf '%s  %s\n' "$sum" "$tmp/$file" | shasum -a 256 -c - >/dev/null
  else
    die "a SHA-256 tool is required to verify the Node.js download"
  fi
  tar -xJf "$tmp/$file" -C "$tmp"
  rm -rf "$base"
  mkdir -p "$TOOLCHAIN"
  mv "$tmp/${file%.tar.xz}" "$base"
  rm -rf "$tmp"
  export PATH="$base/bin:$PATH"
  hash -r
}

install_rust() {
  local version major minor
  if command -v cargo >/dev/null 2>&1; then
    version="$(cargo --version 2>/dev/null | awk '{print $2}' || true)"
    version="${version:-0.0.0}"
    major="${version%%.*}"
    minor="${version#*.}"
    minor="${minor%%.*}"
    if [ "$major" -gt 1 ] || { [ "$major" -eq 1 ] && [ "$minor" -ge 82 ]; }; then
      return 0
    fi
  fi
  log "Installing Rust"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
}

# Resolve the pin: explicit PLACE_ME_REF wins; otherwise the latest
# release tag if the remote is reachable, else the branch. A pinned
# checkout is reproducible; a floating branch is not. Idempotent.
resolve_ref() {
  [ -n "$REF" ] && return 0
  REF="$(git ls-remote --tags --sort=-v:refname "$REPO_URL" 'v[0-9]*' 2>/dev/null | head -n 1 | sed -E 's#.*refs/tags/##; s#\^\{\}##' || true)"
  [ -n "$REF" ] || REF="$BRANCH"
}

binary_asset() {
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) printf 'place-me-linux-x86_64' ;;
    Darwin-arm64) printf 'place-me-macos-arm64' ;;
    Darwin-x86_64) printf 'place-me-macos-x86_64' ;;
    *) return 1 ;;
  esac
}

# Download one named release asset for $REF and verify it against the
# release SHA256SUMS before trusting it. Any failure — no such asset, no
# checksum tool, mismatch, offline — returns 1 and the caller falls back
# to building from source; nothing here is fatal. On success the asset is
# staged at $2 (under $DATA_DIR).
download_verified_asset() {
  local asset="$1" dest="$2"
  [ "${PLACE_ME_NO_BINARY:-0}" = "1" ] && return 1
  case "$REF" in v[0-9]*) ;; *) return 1 ;; esac
  case "$REPO_URL" in
    https://github.com/*|git@github.com:*) ;;
    *) return 1 ;;
  esac
  local base tmp expected actual
  base="${REPO_URL%.git}"
  base="${base/git@github.com:/https://github.com/}"
  tmp="$(mktemp -d)" || return 1
  log "Downloading $asset for $REF"
  curl -fsSL --max-time 900 -o "$tmp/$asset" "$base/releases/download/$REF/$asset" 2>/dev/null \
    || { rm -rf "$tmp"; return 1; }
  curl -fsSL --max-time 60 -o "$tmp/SHA256SUMS" "$base/releases/download/$REF/SHA256SUMS" 2>/dev/null \
    || { rm -rf "$tmp"; return 1; }
  expected="$(awk -v a="$asset" '$2 == a {print $1; exit}' "$tmp/SHA256SUMS")"
  [ -n "$expected" ] || { rm -rf "$tmp"; return 1; }
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "$tmp/$asset" | awk '{print $1}')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "$tmp/$asset" | awk '{print $1}')"
  else
    rm -rf "$tmp"; return 1
  fi
  # Normalise case: SHA256SUMS is lowercase, some tools print upper.
  actual="$(printf '%s' "$actual" | tr '[:upper:]' '[:lower:]')"
  expected="$(printf '%s' "$expected" | tr '[:upper:]' '[:lower:]')"
  if [ "$actual" != "$expected" ]; then
    warn "prebuilt $asset checksum mismatch — refusing it and building from source"
    rm -rf "$tmp"; return 1
  fi
  cp "$tmp/$asset" "$dest" || { rm -rf "$tmp"; return 1; }
  rm -rf "$tmp"
  return 0
}

# Prebuilt backend binary for this platform. Sets BACKEND_BINARY on success.
try_download_binary() {
  local asset
  asset="$(binary_asset)" || return 1
  BACKEND_BINARY="$DATA_DIR/place-me-binary"
  download_verified_asset "$asset" "$BACKEND_BINARY" || { BACKEND_BINARY=""; return 1; }
  chmod 700 "$BACKEND_BINARY" 2>/dev/null || true
  # Unsigned binaries can trip Gatekeeper on first launch; curl does not set
  # the quarantine flag, so this is a best-effort no-op elsewhere.
  if command -v xattr >/dev/null 2>&1; then
    xattr -d com.apple.quarantine "$BACKEND_BINARY" 2>/dev/null || true
  fi
  return 0
}

# Prebuilt frontend bundle (platform-independent). Sets
# FRONTEND_BUNDLE_TGZ on success; the caller extracts it into
# $ROOT/.next-standalone after cloning, and run.sh picks it up there.
try_download_frontend() {
  FRONTEND_BUNDLE_TGZ="$DATA_DIR/place-me-frontend.tar.gz"
  download_verified_asset "place-me-frontend.tar.gz" "$FRONTEND_BUNDLE_TGZ" \
    || { FRONTEND_BUNDLE_TGZ=""; return 1; }
  return 0
}

open_app() {
  [ "$NO_OPEN" = "1" ] && return 0
  [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ] || return 0
  local url="${1:-$APP_URL}"
  local chrome
  for chrome in google-chrome google-chrome-stable chromium chromium-browser brave-browser microsoft-edge; do
    if command -v "$chrome" >/dev/null 2>&1; then
      nohup "$chrome" --app="$url" >/dev/null 2>&1 &
      return 0
    fi
  done
  if command -v xdg-open >/dev/null 2>&1; then
    nohup xdg-open "$url" >/dev/null 2>&1 &
  elif command -v open >/dev/null 2>&1; then
    nohup open "$url" >/dev/null 2>&1 &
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

read_ports() {
  if [ -f "${DATA_DIR}/run.ports" ]; then
    . "${DATA_DIR}/run.ports"
    BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
    APP_URL="http://127.0.0.1:${FRONTEND_PORT}"
  fi
}

# --- live progress page ---------------------------------------------------
# The real frontend doesn't exist until the end of the install, so the
# /download popup can only open afterwards — when the wait is over. A tiny
# stdlib-only progress server (scripts/install-progress-server.py) runs from
# second zero instead: install.sh writes install-progress.json atomically
# (same tmp+mv pattern as update-progress.json in update.sh) and tees build
# output into install.log, and the page polls both every 1.5s. No python3
# and no node means no page — the terminal stays the source of truth, which
# is exactly today's behaviour.
PROGRESS_FILE="${DATA_DIR}/install-progress.json"
INSTALL_LOG="${DATA_DIR}/install.log"
PROGRESS_SERVER_PID=""
PROGRESS_URL=""
INSTALL_RUN_ID="install-$(date -u +%Y%m%dT%H%M%S)-$$"
INSTALL_STARTED_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
INSTALL_STEPS_JSON='"System tools (git, compiler)","Node.js","Rust toolchain","Downloading Place Me","Frontend dependencies","Building the backend","Building the frontend","Starting Place Me"'

sanitize_json() {
  printf '%s' "$1" | tr '\n\r\t"' '   ' | cut -c1-300
}

emit_install_progress() {
  # emit_install_progress <state> <phase> <pct> <stepIndex> <message> <detail> [error] [appUrl]
  local state="$1" phase="$2" pct="$3" step_index="$4" message="$5" detail="${6:-}" error="${7:-}" app_url="${8:-}"
  local bps="${NETWORK_BPS:-0}"
  [[ "$bps" =~ ^[0-9]+$ ]] || bps=0
  local finished=""
  if [ "$state" = "done" ] || [ "$state" = "failed" ]; then
    finished="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  fi
  local tmp="${PROGRESS_FILE}.tmp.$$"
  printf '{"runId":"%s","state":"%s","phase":"%s","pct":%s,"networkBps":%s,"stepIndex":%s,"steps":[%s],"message":"%s","detail":"%s","error":"%s","startedAt":"%s","finishedAt":"%s","appUrl":"%s"}\n' \
    "$(sanitize_json "$INSTALL_RUN_ID")" \
    "$(sanitize_json "$state")" \
    "$(sanitize_json "$phase")" \
    "$pct" \
    "$bps" \
    "$step_index" \
    "$INSTALL_STEPS_JSON" \
    "$(sanitize_json "$message")" \
    "$(sanitize_json "$detail")" \
    "$(sanitize_json "$error")" \
    "$INSTALL_STARTED_AT" \
    "$finished" \
    "$(sanitize_json "$app_url")" > "$tmp" || return 0
  mv "$tmp" "$PROGRESS_FILE" 2>/dev/null || true
  chmod 600 "$PROGRESS_FILE" 2>/dev/null || true
}

# Runs a command with its output teed into the install log the page tails.
# Terminal output is unchanged; the page just gets the same stream.
run_logged() {
  printf '\n==> %s\n' "$*" >>"$INSTALL_LOG" 2>/dev/null || true
  "$@" 2>&1 | tee -a "$INSTALL_LOG"
}

stop_progress_server() {
  if [ -n "${PROGRESS_SERVER_PID:-}" ]; then
    kill "$PROGRESS_SERVER_PID" 2>/dev/null || true
    PROGRESS_SERVER_PID=""
  fi
}

start_progress_page() {
  [ "$NO_OPEN" = "1" ] && return 0
  [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ] || return 0
  # The server script lives in the checkout once cloned; before that (the
  # Rust/Node toolchains install first) fetch it beside this installer by
  # cloning just enough is wasteful — instead the script is also written
  # from the raw URL when the checkout isn't there yet. Simplest robust
  # path: if the checkout exists use its copy; else download the single
  # file (raw.githubusercontent, same origin as this installer).
  local script=""
  if [ -f "$ROOT/scripts/install-progress-server.py" ]; then
    script="$ROOT/scripts/install-progress-server.py"
  else
    script="${DATA_DIR}/install-progress-server.py"
    if [ ! -f "$script" ]; then
      curl -fsSL "https://raw.githubusercontent.com/Santhosh595/place-me/main/scripts/install-progress-server.py" -o "$script" 2>/dev/null || return 0
    fi
  fi
  [ -f "$script" ] || return 0
  # The page injects the shared ETA estimator from beside this script. When
  # the checkout does not exist yet that sibling is fetched here too.
  local eta_dir eta_src
  eta_dir="$(dirname "$script")"
  eta_src="${eta_dir}/install-eta.mjs"
  if [ ! -f "$eta_src" ]; then
    curl -fsSL "https://raw.githubusercontent.com/Santhosh595/place-me/main/scripts/install-eta.mjs" -o "$eta_src" 2>/dev/null || true
  fi

  local server_out="${DATA_DIR}/install-progress-server.out"
  if command -v python3 >/dev/null 2>&1; then
    python3 "$script" --progress "$PROGRESS_FILE" --log "$INSTALL_LOG" --port "${PLACE_ME_PROGRESS_PORT:-3099}" >"$server_out" 2>"${DATA_DIR}/install-progress-server.err" &
  elif command -v node >/dev/null 2>&1; then
    # node fallback: same contract, zero deps — see scripts/install-progress-server.mjs
    local mjs="$ROOT/scripts/install-progress-server.mjs"
    [ -f "$mjs" ] || mjs="${DATA_DIR}/install-progress-server.mjs"
    [ -f "$mjs" ] || return 0
    node "$mjs" --progress "$PROGRESS_FILE" --log "$INSTALL_LOG" --port "${PLACE_ME_PROGRESS_PORT:-3099}" >"$server_out" 2>"${DATA_DIR}/install-progress-server.err" &
  else
    return 0
  fi
  PROGRESS_SERVER_PID=$!
  # The server prints its URL as its first stdout line once bound.
  local i
  for i in $(seq 1 20); do
    PROGRESS_URL="$(head -n 1 "$server_out" 2>/dev/null || true)"
    [ -n "$PROGRESS_URL" ] && break
    kill -0 "$PROGRESS_SERVER_PID" 2>/dev/null || return 0
    sleep 0.25
  done
  [ -n "$PROGRESS_URL" ] || return 0
  open_app "$PROGRESS_URL"
}

# On failure the page must flip to its failed state, not freeze mid-step.
# On success it must NOT be killed here: the browser redirects to the app
# ~1.2s after the done state, and the server self-exits after its grace
# window — killing it in the trap would blank the page mid-handoff.
install_on_exit() {
  local code=$?
  if [ "$code" -ne 0 ]; then
    emit_install_progress "failed" "${INSTALL_PHASE:-install}" "${INSTALL_PCT:-0}" "${INSTALL_STEP:-0}" "Install failed" "See the log tail below — re-running the install command is safe." "exit ${code}"
    stop_progress_server
  fi
  return 0
}
trap install_on_exit EXIT

wait_for_stack() {
  for ((i = 0; i < 240; i++)); do
    read_ports
    if curl -fsS -o /dev/null --max-time 2 "http://${BACKEND_BIND}/health" 2>/dev/null &&
      curl -fsS -o /dev/null --max-time 2 "${APP_URL}/" 2>/dev/null; then
      return 0
    fi
    sleep 0.5
  done
  warn "the app did not become ready at ${APP_URL}"
  return 1
}

mkdir -p "$DATA_DIR"
chmod 700 "$DATA_DIR" 2>/dev/null || true
NETWORK_BPS="$(probe_network_speed)"
# The progress page opens NOW — before git/node/rust, before the clone —
# so the long first-install stretch is never a silent terminal. If no
# python3/node or no display exists, this is a no-op and the terminal
# remains the source of truth (the emits below are cheap file writes).
: >"$INSTALL_LOG" 2>/dev/null || true
INSTALL_PHASE="starting"; INSTALL_PCT="0.01"; INSTALL_STEP="0"
emit_install_progress "running" "starting" "0.01" "0" "Starting the installer…" "Place Me will appear here while it installs — this page updates itself."
start_progress_page

INSTALL_PHASE="tools"; INSTALL_PCT="0.05"; INSTALL_STEP="0"
emit_install_progress "running" "tools" "0.05" "0" "Checking system tools…" "git is always needed. A C compiler + Rust are only needed when no verified prebuilt backend is available."
install_git
# Fast path first: resolve the tag and try the checksum-verified prebuilt
# backend before installing the Rust toolchain or C build tools. Any
# failure falls back to the from-source path below.
resolve_ref
if try_download_binary; then
  log "Using the prebuilt backend for $REF (checksum verified) — skipping the Rust toolchain and C build tools"
else
  BACKEND_BINARY=""
  warn "No verified prebuilt backend for $REF on this platform; building from source instead."
  install_build_tools
fi
# Frontend bundle is independent of the backend binary: try it either way.
# Node is still needed to RUN the bundle, just not npm ci / next build.
FRONTEND_BUNDLE_TGZ=""
if try_download_frontend; then
  log "Using the prebuilt frontend bundle for $REF (checksum verified) — skipping npm ci and the frontend build"
else
  warn "No verified prebuilt frontend bundle for $REF; building the frontend from source instead."
fi
open_install_popup 0

INSTALL_PHASE="node"; INSTALL_PCT="0.12"; INSTALL_STEP="1"
emit_install_progress "running" "node" "0.12" "1" "Installing Node.js…" "Needed to build the frontend. Skipped if already present."
run_logged install_node
# run_logged pipes through tee, so install_node's PATH export happened in a
# subshell and is lost here. Re-export the portable Node bin dir if present.
if [ -x "$TOOLCHAIN/node/bin/node" ]; then
  export PATH="$TOOLCHAIN/node/bin:$PATH"
  hash -r
fi
open_install_popup 1

if [ -z "$BACKEND_BINARY" ]; then
  INSTALL_PHASE="rust"; INSTALL_PCT="0.20"; INSTALL_STEP="2"
  emit_install_progress "running" "rust" "0.20" "2" "Installing the Rust toolchain…" "Needed to build the backend. Skipped if cargo ≥ 1.82 is present."
  run_logged install_rust
  # Same subshell issue as Node above: install_rust sourced ~/.cargo/env
  # inside run_logged's pipeline, so re-source it in this shell.
  if [ -f "$HOME/.cargo/env" ]; then
    . "$HOME/.cargo/env"
  fi
  open_install_popup 2
fi

log "Installing Place Me at ref $REF"
INSTALL_PHASE="download"; INSTALL_PCT="0.30"; INSTALL_STEP="3"
emit_install_progress "running" "download" "0.30" "3" "Downloading Place Me ($REF)…" "Cloning the repository — on a slow connection this is the visible part."

if [ -d "$ROOT/.git" ]; then
  log "Updating $ROOT"
  run_logged git -C "$ROOT" fetch --prune --tags origin || die "could not fetch updates for $ROOT; check the connection and rerun"
  if [ "$REF" = "$BRANCH" ]; then
    run_logged git -C "$ROOT" pull --ff-only || die "could not fast-forward $ROOT; move local changes aside and rerun"
  else
    run_logged git -C "$ROOT" checkout "$REF" || die "could not check out $REF in $ROOT"
  fi
elif [ -e "$ROOT" ]; then
  die "$ROOT exists but is not a git checkout; move it aside or set PLACE_ME_DIR"
else
  log "Cloning Place Me into $ROOT"
  run_logged git clone --branch "$REF" "$REPO_URL" "$ROOT" || { run_logged git clone "$REPO_URL" "$ROOT" && run_logged git -C "$ROOT" checkout "$REF"; }
fi
open_install_popup 3

cd "$ROOT"
unset PYTHONPATH || true
if [ -f .env ]; then
  set -a; . ./.env; set +a
  DATA_DIR="${PLACE_ME_DATA_DIR:-$HOME/.local/share/place-me}"
  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR" 2>/dev/null || true
  export PLACE_ME_DATA_DIR="$DATA_DIR"
fi

PORTS="$("$ROOT/run.sh" --print-ports 2>/dev/null | tail -n 1 || true)"
if [[ "$PORTS" =~ ^backend=([0-9]+)[[:space:]]+frontend=([0-9]+)$ ]]; then
  BACKEND_PORT="${BASH_REMATCH[1]}"
  FRONTEND_PORT="${BASH_REMATCH[2]}"
  BACKEND_BIND="127.0.0.1:${BACKEND_PORT}"
  APP_URL="http://127.0.0.1:${FRONTEND_PORT}"
fi
export PLACE_ME_PORT="$BACKEND_PORT"
export PORT="$FRONTEND_PORT"

# Extract the prebuilt frontend bundle (if staged) into .next-standalone.
# run.sh prefers a fresh source build (.next/BUILD_ID) over the bundle, so
# remove any stale .next here — otherwise an old build would shadow the
# bundle this install just verified. Extraction failure falls back to a
# source build below.
if [ -n "$FRONTEND_BUNDLE_TGZ" ] && [ -f "$FRONTEND_BUNDLE_TGZ" ]; then
  log "Installing the prebuilt frontend bundle"
  rm -rf .next-standalone .next
  mkdir -p .next-standalone
  if tar -xzf "$FRONTEND_BUNDLE_TGZ" -C .next-standalone 2>/dev/null && [ -f .next-standalone/server.js ]; then
    :
  else
    warn "prebuilt frontend bundle could not be extracted — building the frontend from source instead"
    FRONTEND_BUNDLE_TGZ=""
    rm -rf .next-standalone
  fi
fi

if [ -n "$FRONTEND_BUNDLE_TGZ" ]; then
  INSTALL_PHASE="deps"; INSTALL_PCT="0.45"; INSTALL_STEP="4"
  emit_install_progress "running" "deps" "0.45" "4" "Installing the prebuilt frontend…" "Checksum-verified bundle from the $REF release — no npm install or frontend build needed."
  open_install_popup 3.5
else
  log "Installing frontend dependencies"
  INSTALL_PHASE="deps"; INSTALL_PCT="0.45"; INSTALL_STEP="4"
  emit_install_progress "running" "deps" "0.45" "4" "Installing frontend dependencies…" "npm is fetching the packages the UI needs."
  open_install_popup 3.5
  run_logged npm ci
fi

if [ -n "$BACKEND_BINARY" ] && [ -f "$BACKEND_BINARY" ]; then
  log "Installing the prebuilt backend"
  INSTALL_PHASE="build-backend"; INSTALL_PCT="0.55"; INSTALL_STEP="5"
  emit_install_progress "running" "build-backend" "0.55" "5" "Installing the prebuilt backend…" "Checksum-verified download from the $REF release — no Rust build needed."
  open_install_popup 4
  mkdir -p target/release
  cp "$BACKEND_BINARY" target/release/place-me
  chmod +x target/release/place-me
else
  log "Building the backend"
  INSTALL_PHASE="build-backend"; INSTALL_PCT="0.55"; INSTALL_STEP="5"
  emit_install_progress "running" "build-backend" "0.55" "5" "Building the backend…" "This is the slow part of a first install (several minutes). The log tail below shows it working."
  open_install_popup 4
  run_logged cargo build --release -p place-me-cli
fi

if [ -n "$FRONTEND_BUNDLE_TGZ" ]; then
  INSTALL_PHASE="build-frontend"; INSTALL_PCT="0.75"; INSTALL_STEP="6"
  emit_install_progress "running" "build-frontend" "0.75" "6" "Prebuilt frontend ready." "Bundle extracted — run.sh will serve it with Node directly."
  open_install_popup 4.5
else
  log "Building the frontend"
  INSTALL_PHASE="build-frontend"; INSTALL_PCT="0.75"; INSTALL_STEP="6"
  emit_install_progress "running" "build-frontend" "0.75" "6" "Building the frontend…" "Compiling the web app the browser will show."
  open_install_popup 4.5
  PLACE_ME_API_ORIGIN="http://${BACKEND_BIND}" run_logged npm run build
fi

mkdir -p "$HOME/.local/bin"
ln -sf "$ROOT/bin/place-me" "$HOME/.local/bin/place-me"
chmod +x "$ROOT/bin/place-me" "$ROOT/run.sh" "$ROOT/update.sh" 2>/dev/null || true

if [ -n "${DISPLAY:-}" ] && [ -x "$ROOT/scripts/install-desktop.sh" ]; then
  log "Installing the desktop launcher"
  "$ROOT/scripts/install-desktop.sh" >/dev/null 2>&1 || warn "the desktop launcher could not be installed"
fi

if [ "$NO_START" = "1" ]; then
  INSTALL_PHASE="done"; INSTALL_PCT="1"; INSTALL_STEP="7"
  emit_install_progress "done" "done" "1" "7" "Installed (not started)." "Start it with: $ROOT/run.sh" "" ""
  printf '\nInstalled. Start it with: %s/run.sh\n' "$ROOT"
  exit 0
fi

read_ports
if curl -fsS -o /dev/null --max-time 2 "http://${BACKEND_BIND}/health" 2>/dev/null; then
  INSTALL_PHASE="done"; INSTALL_PCT="1"; INSTALL_STEP="7"
  emit_install_progress "done" "done" "1" "7" "Place Me is already running." "" "" "$APP_URL"
  printf '\nPlace Me is already running at %s\n' "$APP_URL"
  open_app "$APP_URL"
  exit 0
fi

if [ "$FOREGROUND" = "1" ]; then
  log "Starting Place Me in this terminal"
  emit_install_progress "running" "start" "0.90" "7" "Starting Place Me…" "Handing over to the app — this page will redirect when it's up." "" "$APP_URL"
  # With a prebuilt bundle extracted, run.sh must not rebuild the frontend
  # from source (it would also shadow the bundle). The backend was likewise
  # already built/downloaded above, so skip-build is correct here.
  if [ -n "$FRONTEND_BUNDLE_TGZ" ]; then
    export PLACE_ME_SKIP_BUILD=1
  fi
  exec ./run.sh
fi

log "Starting Place Me"
INSTALL_PHASE="start"; INSTALL_PCT="0.85"; INSTALL_STEP="7"
emit_install_progress "running" "start" "0.85" "7" "Starting Place Me…" "Launching the backend and frontend."
open_install_popup 5
PLACE_ME_SKIP_BUILD=1 nohup ./run.sh >>"${DATA_DIR}/run.log" 2>&1 &
printf '%s\n' "$!" >"${DATA_DIR}/install-supervisor.pid"
chmod 600 "${DATA_DIR}/install-supervisor.pid" 2>/dev/null || true
open_install_popup 5.5

if wait_for_stack; then
  read_ports
  open_install_popup 6
  INSTALL_PHASE="done"; INSTALL_PCT="1"; INSTALL_STEP="7"
  emit_install_progress "done" "done" "1" "7" "Place Me is installed and running." "" "" "$APP_URL"
  cat <<EOF

  Place Me is installed and running.

    app       ${APP_URL}
    data      ${DATA_DIR}
    logs      ${DATA_DIR}/run.log
    command   place-me status | place-me update | place-me stop

  The first run starts empty. Everything you create stays in the data directory.

EOF
  open_app "$APP_URL"
else
  printf '\nThe build finished but the app did not start. See %s/run.log\n' "$DATA_DIR" >&2
  exit 1
fi
