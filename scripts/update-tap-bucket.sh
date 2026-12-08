#!/usr/bin/env bash
# Write the Homebrew formula and the Scoop manifest for a release.
#
# Usage: scripts/update-tap-bucket.sh VERSION SHA_DIR TAP_DIR BUCKET_DIR
#   VERSION     release version without the v, e.g. 0.1.5
#   SHA_DIR     holds the release's mosh-rs-v<VERSION>-<target>.{tar.gz,zip}.sha256
#               files (the archives themselves are not needed)
#   TAP_DIR     a checkout of github.com/Arunjay4213/homebrew-mosh-rs;
#               Formula/mosh-rs.rb is overwritten
#   BUCKET_DIR  a checkout of github.com/Arunjay4213/scoop-mosh-rs;
#               bucket/mosh-rs.json is overwritten
#
# The files are generated from packaging/homebrew/mosh-rs.rb and
# packaging/scoop/mosh-rs.json, which are the only place to change them:
# @VERSION@ becomes the version and @SHA256:<target>@ the hash from that
# target's .sha256 file. Exits 1 if a hash is missing or a result does not
# parse. Commits nothing; the Release workflow commits and pushes.
set -euo pipefail

[ $# -eq 4 ] || { sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//' >&2; exit 2; }
version=${1#v}
sha_dir=$2
tap=$3
bucket=$4
root=$(cd "$(dirname "$0")/.." && pwd)

render() { # render TEMPLATE OUT
    local text target ext file hash targets
    text=$(cat "$1")
    mapfile -t targets < <(grep -o '@SHA256:[^@]*@' "$1" | sort -u | sed 's/^@SHA256://; s/@$//')
    for target in "${targets[@]}"; do
        case $target in *-windows-*) ext=zip ;; *) ext=tar.gz ;; esac
        file=$sha_dir/mosh-rs-v$version-$target.$ext.sha256
        [ -f "$file" ] || { echo "update-tap-bucket: $file is missing" >&2; exit 1; }
        hash=$(awk '{ print $1; exit }' "$file")
        [[ $hash =~ ^[0-9a-f]{64}$ ]] || { echo "update-tap-bucket: no sha256 in $file" >&2; exit 1; }
        text=${text//"@SHA256:$target@"/$hash}
    done
    text=${text//@VERSION@/$version}
    if grep -q '@[A-Z0-9]*[:@]' <<< "$text"; then
        echo "update-tap-bucket: placeholder left in $2" >&2
        exit 1
    fi
    mkdir -p "$(dirname "$2")"
    printf '%s\n' "$text" > "$2"
}

# The formula template starts with comment lines about itself; the tap gets
# the formula from `class` on.
formula=$(mktemp)
trap 'rm -f "$formula"' EXIT
sed -n '/^class /,$p' "$root/packaging/homebrew/mosh-rs.rb" > "$formula"
render "$formula" "$tap/Formula/mosh-rs.rb"
render "$root/packaging/scoop/mosh-rs.json" "$bucket/bucket/mosh-rs.json"

if command -v ruby > /dev/null; then
    ruby -c "$tap/Formula/mosh-rs.rb" > /dev/null
fi
jq -e . "$bucket/bucket/mosh-rs.json" > /dev/null
echo "$tap/Formula/mosh-rs.rb"
echo "$bucket/bucket/mosh-rs.json"
