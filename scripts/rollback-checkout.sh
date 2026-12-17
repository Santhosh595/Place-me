#!/usr/bin/env bash
# Restore a checkout to a known-good commit. Used by update.sh when a fresh
# build fails, and exercised directly by tests/update-rollback.sh.
set -euo pipefail

ROOT="${1:-.}"
REF="${2:?usage: rollback-checkout.sh <root> <ref>}"

cd "$ROOT"
[[ -d .git ]] || { printf 'not a git checkout: %s\n' "$ROOT" >&2; exit 1; }
git rev-parse --verify "$REF^{commit}" >/dev/null 2>&1 || {
  printf 'unknown rollback ref: %s\n' "$REF" >&2
  exit 1
}
if ! git diff --quiet || ! git diff --cached --quiet; then
  printf 'refusing rollback: checkout has local changes\n' >&2
  exit 1
fi

git reset --hard "$REF" >/dev/null
printf 'rolled back to %s\n' "$(git rev-parse --short HEAD)"
