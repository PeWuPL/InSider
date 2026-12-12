#!/usr/bin/env bash
# Application version computed from git history (Conventional Commits).
# The commit that added this file is the base (0.1.0); every later non-merge commit
# bumps the version: a breaking change -> major, `feat` -> minor, anything else -> patch.
# Do not rename this file - its first commit marks the starting point.
# Needs the full history: a shallow clone (`--depth 1`) yields a too low version.
# Usage: `scripts/version.sh` prints the version; `APP_VERSION` in the env overrides it.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -n "${APP_VERSION:-}" ]; then echo "$APP_VERSION"; exit 0; fi

major=0 minor=1 patch=0
base=$(git log --diff-filter=A --format=%H -- scripts/version.sh 2>/dev/null | tail -n 1 || true)
if [ -z "$base" ]; then echo "0.1.0"; exit 0; fi

FS=$'\x1f'
while IFS= read -r -d $'\x1e' rec; do
  rec=${rec#$'\n'}
  [ -n "$rec" ] || continue
  subject=${rec%%"$FS"*}
  body=${rec#*"$FS"}
  if [[ $subject =~ ^[A-Za-z0-9_]+(\([^\)]*\))?!: ]] || grep -qE '^BREAKING[ -]CHANGE:' <<<"$body"; then
    major=$((major + 1)) minor=0 patch=0
  elif [[ $subject =~ ^feat(\([^\)]*\))?: ]]; then
    minor=$((minor + 1)) patch=0
  else
    patch=$((patch + 1))
  fi
done < <(git log --no-merges --topo-order --reverse --format="%s${FS}%b"$'\x1e' "$base..HEAD")

echo "$major.$minor.$patch"
