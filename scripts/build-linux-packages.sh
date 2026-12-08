#!/usr/bin/env bash
# Build the mosh-rs .deb and .rpm from an extracted Linux release archive.
#
# Usage: scripts/build-linux-packages.sh ARCHIVE_DIR VERSION OUT_DIR
#   ARCHIVE_DIR  the folder a mosh-rs-<ref>-<arch>-unknown-linux-musl.tar.gz
#                unpacks to (static mosh, mosh-client, mosh-server, LICENSE,
#                README.md, man/*.1, bash-completion/mosh); the CPU comes from its name
#   VERSION      package version without the v, e.g. 0.1.5
#   OUT_DIR      where the .deb, .rpm and their .sha256 files go
#
# Needs nfpm on PATH (or NFPM=/path/to/nfpm). The package layout, name and
# conflicts are in packaging/nfpm.yaml.
set -euo pipefail

[ $# -eq 3 ] || { sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//' >&2; exit 2; }
src=$(cd "$1" && pwd)
version=$2
mkdir -p "$3"
out=$(cd "$3" && pwd)
nfpm=${NFPM:-nfpm}

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

case $(basename "$src") in
    *-x86_64-unknown-linux-musl) arch=amd64 ;;
    *-aarch64-unknown-linux-musl) arch=arm64 ;;
    *)
        echo "build-linux-packages: cannot tell the CPU from the folder name $src" >&2
        exit 2
        ;;
esac
for f in mosh mosh-client mosh-server LICENSE README.md man/mosh.1 man/mosh-client.1 man/mosh-server.1 bash-completion/mosh; do
    [ -f "$src/$f" ] || { echo "build-linux-packages: $src/$f is missing" >&2; exit 1; }
done

# nfpm runs in a staging folder with the layout packaging/nfpm.yaml names.
# Man pages are installed gzipped; -n leaves out the name and time, so the
# same page gives the same bytes.
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/bin" "$stage/man" "$stage/bash-completion"
cp "$src/bash-completion/mosh" "$stage/bash-completion/"
cp "$src/mosh" "$src/mosh-client" "$src/mosh-server" "$stage/bin/"
for p in mosh mosh-client mosh-server; do
    gzip -9n -c "$src/man/$p.1" > "$stage/man/$p.1.gz"
done
cp "$src/LICENSE" "$src/README.md" packaging/debian-copyright "$stage/"

export ARCH=$arch VERSION=$version
for packager in deb rpm; do
    (cd "$stage" && "$nfpm" package --config "$root/packaging/nfpm.yaml" --packager "$packager" --target "$out" >&2)
done
# nfpm names them mosh-rs_<version>-1_<arch>.deb and mosh-rs-<version>-1.<arch>.rpm.
rpm_arch=$([ "$arch" = amd64 ] && echo x86_64 || echo aarch64)
cd "$out"
for f in "mosh-rs_${version}-1_${arch}.deb" "mosh-rs-${version}-1.${rpm_arch}.rpm"; do
    [ -f "$f" ] || { echo "build-linux-packages: nfpm did not write $f" >&2; exit 1; }
    sha256sum "$f" > "$f.sha256"
    echo "$out/$f"
done
