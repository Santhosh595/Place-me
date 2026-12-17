#!/usr/bin/env bash
# Exercises the update rollback helper and the EXIT trap in update.sh itself.
# No network, no build, no running stack: a scratch git repo is enough.
set -euo pipefail

ROOT_REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }
ok() { printf 'ok: %s\n' "$*"; }

repo="$WORK/checkout"
mkdir -p "$repo/scripts"
cp "$ROOT_REPO/scripts/rollback-checkout.sh" "$repo/scripts/"
git -C "$repo" init -q
git -C "$repo" config user.email test@example.invalid
git -C "$repo" config user.name Test
printf 'one\n' > "$repo/version.txt"
git -C "$repo" add version.txt
git -C "$repo" commit -qm first
FIRST="$(git -C "$repo" rev-parse HEAD)"
printf 'two\n' > "$repo/version.txt"
git -C "$repo" commit -qam second
SECOND="$(git -C "$repo" rev-parse HEAD)"

bash -n "$ROOT_REPO/update.sh" || fail "update.sh does not parse"
bash -n "$ROOT_REPO/scripts/rollback-checkout.sh" || fail "rollback-checkout.sh does not parse"
ok "update scripts parse"

# A dirty checkout must be refused, not silently discarded.
printf 'local edit\n' > "$repo/version.txt"
if bash "$ROOT_REPO/scripts/rollback-checkout.sh" "$repo" "$FIRST" >/dev/null 2>&1; then
  fail "rollback overwrote a dirty checkout"
fi
[ "$(git -C "$repo" rev-parse HEAD)" = "$SECOND" ] || fail "HEAD moved during refused rollback"
git -C "$repo" checkout -q -- version.txt
ok "dirty checkout refuses rollback"

# The actual trap from update.sh must restore the previous commit on failure.
emit_progress() { :; }
OLD_HEAD="$FIRST"
UPDATE_COMPLETE=0
eval "$(sed -n '/^on_update_exit()/,/^}/p' "$ROOT_REPO/update.sh")"
ROOT="$repo"
set +e
(exit 7)
on_update_exit
set -e
[ "$(git -C "$repo" rev-parse HEAD)" = "$FIRST" ] || fail "update.sh trap did not roll back"
ok "update.sh EXIT trap restores the previous commit"

# A successful update must leave the new commit in place.
git -C "$repo" reset --hard -q "$SECOND"
UPDATE_COMPLETE=1
on_update_exit
[ "$(git -C "$repo" rev-parse HEAD)" = "$SECOND" ] || fail "successful update was rolled back"
ok "successful update is not rolled back"

if bash "$ROOT_REPO/scripts/rollback-checkout.sh" "$repo" "does-not-exist" >/dev/null 2>&1; then
  fail "unknown rollback ref was accepted"
fi
ok "unknown rollback ref is rejected"

printf 'update rollback: 5 checks passed\n'
