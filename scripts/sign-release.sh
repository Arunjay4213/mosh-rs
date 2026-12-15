#!/usr/bin/env bash
# Sign a published release with the two mosh-rs release keys and upload the signatures.
# Runs on the maintainer's own machine: the private keys never go to GitHub (docs/SIGNING.md).
# Usage: scripts/sign-release.sh v0.1.5 [--no-upload]
#
# For every asset of the release it checks the asset against its .sha256, then writes
#   <asset>.sig     OpenPGP v4, Ed25519 (gpg and sqv can verify it)
#   <asset>.v6.sig  OpenPGP v6, ML-DSA-87 + Ed448 (post-quantum; sq and sqv 1.5 or later)
# It also packs the tag's source with git archive as mosh-rs-<version>-source.tar.gz and signs
# that, because GitHub builds its own source archives on request and they cannot carry a signature.
# Needs sq 1.4 or later built with OpenSSL 3.5 or later (for ML-DSA), gh, git and sha256sum.
set -euo pipefail

tag=${1:?usage: scripts/sign-release.sh vX.Y.Z [--no-upload]}
upload=yes
[ "${2:-}" = "--no-upload" ] && upload=no
repo=${MOSH_RS_REPO:-Arunjay4213/mosh-rs}
keys=${MOSH_RS_SIGNING_DIR:-$HOME/.local/share/mosh-rs-signing}
root=$(cd "$(dirname "$0")/.." && pwd)
version=${tag#v}

for f in v4.key.pgp v6.key.pgp; do
  [ -r "$keys/$f" ] || { echo "missing private key $keys/$f" >&2; exit 1; }
done
# The public keys in the repository must be the ones that belong to the private keys.
for v in v4 v6; do
  want=$(sq inspect "$root/packaging/keys/mosh-rs-release-$v.asc" | sed -n 's/^ *Fingerprint: //p' | head -1)
  have=$(sq inspect "$keys/$v.key.pgp" | sed -n 's/^ *Fingerprint: //p' | head -1)
  [ -n "$want" ] && [ "$want" = "$have" ] || { echo "$v: private key $have does not match packaging/keys ($want)" >&2; exit 1; }
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"

echo "== downloading the assets of $tag"
gh release download "$tag" --repo "$repo" --dir assets
cd assets
rm -f -- *.sig

echo "== source archive of $tag"
git -C "$root" fetch -q origin "refs/tags/$tag:refs/tags/$tag"
src="mosh-rs-$version-source.tar.gz"
git -C "$root" archive --format=tar.gz --prefix="mosh-rs-$version/" -o "$PWD/$src" "$tag"
sha256sum "$src" > "$src.sha256"

echo "== checking every asset against its .sha256"
n=0
for sum in *.sha256; do
  sha256sum -c --quiet "$sum"
  n=$((n + 1))
done
for f in *; do
  case "$f" in *.sha256) continue ;; esac
  [ -f "$f.sha256" ] || { echo "$f has no .sha256" >&2; exit 1; }
done
echo "$n assets match"

echo "== signing"
for f in *; do
  case "$f" in *.sha256) continue ;; esac
  sq sign --binary --signer-file "$keys/v4.key.pgp" --signature-file "$f.sig" "$f" 2>/dev/null
  sq sign --binary --signer-file "$keys/v6.key.pgp" --signature-file "$f.v6.sig" "$f" 2>/dev/null
  sq verify --signer-file "$root/packaging/keys/mosh-rs-release-v4.asc" --signature-file "$f.sig" "$f" >/dev/null 2>&1
  sq verify --signer-file "$root/packaging/keys/mosh-rs-release-v6.asc" --signature-file "$f.v6.sig" "$f" >/dev/null 2>&1
  echo "signed and verified $f"
done

if [ "$upload" = no ]; then
  out="$root/target/signatures-$tag"
  mkdir -p "$out"
  cp -- *.sig "$src" "$src.sha256" "$out/"
  echo "== not uploaded; signatures are in $out"
  exit 0
fi
echo "== uploading"
gh release upload "$tag" --repo "$repo" --clobber -- *.sig "$src" "$src.sha256"
echo "== done: $(ls -- *.sig | wc -l) signatures on $tag"
