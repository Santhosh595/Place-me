#!/usr/bin/env bash
#
# Opt-in automatic updater. Off unless PLACE_ME_AUTO_UPDATE=1.
#
# Run it from cron or a systemd timer, for example:
#   PLACE_ME_AUTO_UPDATE=1 PLACE_ME_UPDATE_INTERVAL=21600 scripts/auto-update.sh
#
# It checks first. An update is applied only when the tracked branch is behind
# its upstream and the checkout has no tracked local changes.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# Enabled by env OR the persisted Updates-page toggle (0038 migration).
auto_enabled() {
  [[ "${PLACE_ME_AUTO_UPDATE:-0}" == "1" ]] && return 0
  local db="${PLACE_ME_DATA_DIR:-$HOME/.local/share/place-me}/place-me.db"
  command -v sqlite3 >/dev/null 2>&1 && [[ -f "$db" ]] || return 1
  [[ "$(sqlite3 "$db" "SELECT auto_update FROM user_preferences LIMIT 1;" 2>/dev/null || true)" == "1" ]]
}
if ! auto_enabled; then
  printf 'Automatic updates are off. Enable them in Updates or set PLACE_ME_AUTO_UPDATE=1.\n'
  exit 0
fi

INTERVAL="${PLACE_ME_UPDATE_INTERVAL:-21600}"
case "$INTERVAL" in
  ''|*[!0-9]*) printf 'PLACE_ME_UPDATE_INTERVAL must be a whole number of seconds.\n' >&2; exit 2 ;;
esac

while true; do
  auto_enabled || sleep "$INTERVAL"
  auto_enabled || continue
  code=0
  ./update.sh --check --quiet || code=$?
  if [[ "$code" -eq 10 ]]; then
    ./update.sh --auto || printf 'Automatic update failed; see %s/update.log\n' "${PLACE_ME_DATA_DIR:-$HOME/.local/share/place-me}" >&2
  elif [[ "$code" -ne 0 ]]; then
    printf 'Update check failed (exit %s); will retry.\n' "$code" >&2
  fi
  sleep "$INTERVAL"
done
