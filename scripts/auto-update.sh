#!/usr/bin/env bash
#
# Opt-in automatic updater. Off unless CAREER_OS_AUTO_UPDATE=1.
#
# Run it from cron or a systemd timer, for example:
#   CAREER_OS_AUTO_UPDATE=1 CAREER_OS_UPDATE_INTERVAL=21600 scripts/auto-update.sh
#
# It checks first. An update is applied only when the tracked branch is behind
# its upstream and the checkout has no tracked local changes.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ "${CAREER_OS_AUTO_UPDATE:-0}" != "1" ]]; then
  printf 'Automatic updates are off. Set CAREER_OS_AUTO_UPDATE=1 to enable.\n'
  exit 0
fi

INTERVAL="${CAREER_OS_UPDATE_INTERVAL:-21600}"
case "$INTERVAL" in
  ''|*[!0-9]*) printf 'CAREER_OS_UPDATE_INTERVAL must be a whole number of seconds.\n' >&2; exit 2 ;;
esac

while true; do
  code=0
  ./update.sh --check --quiet || code=$?
  if [[ "$code" -eq 10 ]]; then
    ./update.sh --auto || printf 'Automatic update failed; see %s/update.log\n' "${CAREER_OS_DATA_DIR:-$HOME/.local/share/career-os}" >&2
  elif [[ "$code" -ne 0 ]]; then
    printf 'Update check failed (exit %s); will retry.\n' "$code" >&2
  fi
  sleep "$INTERVAL"
done
