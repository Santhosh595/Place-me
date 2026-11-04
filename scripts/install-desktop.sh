#!/usr/bin/env bash
#
# install-desktop.sh — add Career OS to the application menu and desktop.
#
# It writes a per-user .desktop entry that starts both processes on demand and
# opens the UI in a Chrome app window. It never edits the repository.
#
# Pass --autostart to also start Career OS when you log in. Personal data stays
# in ${CAREER_OS_DATA_DIR:-~/.local/share/career-os}, never in the repository.
set -euo pipefail

AUTOSTART=0
for arg in "$@"; do
  case "$arg" in
    --autostart) AUTOSTART=1 ;;
    -h|--help)
      printf 'usage: %s [--autostart]\n' "$0"
      printf '  --autostart  also start Career OS at login\n'
      exit 0
      ;;
    *)
      printf 'unknown option: %s\n' "$arg" >&2
      exit 2
      ;;
  esac
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_DIR="${HOME}/.local/share/icons/hicolor/scalable/apps"
DESKTOP_DIR="${XDG_DESKTOP_DIR:-$(xdg-user-dir DESKTOP 2>/dev/null || printf '%s/Desktop' "$HOME")}"
ENTRY="${APP_DIR}/career-os.desktop"
ICON="${ICON_DIR}/career-os.svg"
DATA_DIR="${CAREER_OS_DATA_DIR:-${HOME}/.local/share/career-os}"
AUTOSTART_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/autostart"

mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR" "$DESKTOP_DIR" "$DATA_DIR"
chmod 700 "$DATA_DIR"
ln -sf "$ROOT/bin/career-os-app" "$BIN_DIR/career-os-app"
install -m 644 "$ROOT/app/icon.svg" "$ICON"

write_entry() {
  local target="$1"
  cat >"$target" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=Career OS
GenericName=Student career workspace
Comment=Opportunities, applications, documents, and the Scam Shield
Exec=${BIN_DIR}/career-os-app
Icon=career-os
Terminal=false
Categories=Office;Education;
Keywords=career;jobs;internship;resume;
StartupNotify=true
StartupWMClass=127.0.0.1
Actions=Stop;

[Desktop Action Stop]
Name=Stop Career OS
Exec=${BIN_DIR}/career-os stop
EOF
  chmod 755 "$target"
}

write_entry "$ENTRY"
write_entry "${DESKTOP_DIR}/career-os.desktop"

if [ "$AUTOSTART" -eq 1 ]; then
  mkdir -p "$AUTOSTART_DIR"
  write_entry "${AUTOSTART_DIR}/career-os.desktop"
fi

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi
if command -v gio >/dev/null 2>&1; then
  gio set "${DESKTOP_DIR}/career-os.desktop" metadata::trusted true >/dev/null 2>&1 || true
fi

printf 'Installed Career OS launcher:\n'
printf '  menu     %s\n' "$ENTRY"
printf '  desktop  %s\n' "${DESKTOP_DIR}/career-os.desktop"
printf '  icon     %s\n' "$ICON"
printf '  data     %s\n' "$DATA_DIR"
if [ "$AUTOSTART" -eq 1 ]; then
  printf '  autostart %s\n' "${AUTOSTART_DIR}/career-os.desktop"
else
  printf '  autostart off (rerun with --autostart to start at login)\n'
fi
