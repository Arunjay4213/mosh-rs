#!/bin/sh
# Print the GitHub release notes for a version: packaging/release-notes-head.md
# (intro and install table) with @VERSION@ filled in, then the body of the
# CHANGELOG.md section "## [VERSION]". Exits 1 when CHANGELOG.md has no such
# section or it is empty. The Release workflow runs it (.github/workflows/release.yml).
# Usage: scripts/release-notes.sh VERSION   (0.1.6 or v0.1.6)
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
version=${1:?usage: scripts/release-notes.sh VERSION}
version=${version#v}
section=$(awk -v h="## [$version]" '
	index($0, h) == 1 { found = 1; next }
	found && (/^## \[/ || /^\[[^]]*\]: /) { exit }
	found { print }' "$root/CHANGELOG.md" | sed '/./,$!d')
if [ -z "$section" ]; then
	echo "release-notes: CHANGELOG.md has no section '## [$version]' (or it is empty)" >&2
	exit 1
fi
sed "s/@VERSION@/$version/g" "$root/packaging/release-notes-head.md"
printf '%s\n' "$section"
