#!/bin/sh
# Print the GitHub release body for a desktop-vX.Y.Z tag.
#
# The section comes from CHANGELOG.md so release notes are reviewed with the
# code. The compare link is derived from the previous tag.
set -eu

tag=${1:?usage: release-notes.sh <tag>}
version=${tag#desktop-v}
repo=${GITHUB_REPOSITORY:-Cenuon/omdb}

body=$(awk -v ver="$version" '
  /^## \[/ {
    if (found) exit
    if (index($0, "[" ver "]") > 0) { found = 1; next }
  }
  found {
    if (!started && $0 ~ /^[[:space:]]*$/) next
    started = 1
    print
  }
' CHANGELOG.md)

if [ -z "$body" ]; then
  echo "release-notes: CHANGELOG.md has no section for $version" >&2
  exit 1
fi

printf '%s\n' "$body"

prev=$(git describe --tags --abbrev=0 "$tag^" 2>/dev/null || true)
if [ -n "$prev" ]; then
  printf '\n**Full Changelog**: https://github.com/%s/compare/%s...%s\n' \
    "$repo" "$prev" "$tag"
fi