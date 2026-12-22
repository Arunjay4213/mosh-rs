#!/usr/bin/env bash
# Print the SHA-256 list of a release's mosh-server binaries, in the form the
# client build takes in MOSH_RS_SERVER_SHA256 (PLAN.md section 13.4):
#   <target>=<hex>,<target>=<hex>,...
# With it, `mosh` installs only these exact servers on hosts that have none.
#
# Usage: scripts/server-hashes.sh DIR
#   DIR holds mosh-server-<target>/mosh-server for every Unix target.
# A missing target is an error, so a release cannot ship with a short list.
set -euo pipefail

dir=${1:?usage: scripts/server-hashes.sh DIR}
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d ' ' -f 1; }

list=
for target in x86_64-unknown-linux-musl aarch64-unknown-linux-musl \
    armv7-unknown-linux-musleabihf arm-unknown-linux-musleabihf \
    aarch64-apple-darwin x86_64-apple-darwin; do
    file=$dir/mosh-server-$target/mosh-server
    [ -s "$file" ] || { echo "server-hashes: $file is missing or empty" >&2; exit 1; }
    hash=$(sha256 "$file")
    [ ${#hash} = 64 ] || { echo "server-hashes: no SHA-256 for $file" >&2; exit 1; }
    list+=${list:+,}$target=$hash
done
printf '%s\n' "$list"
