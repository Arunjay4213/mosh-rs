# Release signatures

Every release asset has two detached OpenPGP signatures next to it (issue #84).
They let you check that a file was published by the maintainer, even if the place you downloaded it from was tampered with.
Releases from v0.1.5 on are signed.

| File | Key | Who can verify it |
| --- | --- | --- |
| `<asset>.sig` | OpenPGP v4, Ed25519 | GnuPG, `sqv`, `sq` |
| `<asset>.v6.sig` | OpenPGP v6 (RFC 9580), ML-DSA-87 + Ed448, post-quantum | `sqv` 1.5 or later and `sq` 1.4 or later, built with OpenSSL 3.5 or later |

The two keys:

| Key | Fingerprint | Public key |
| --- | --- | --- |
| v4 | `5F139ABA807AB18A1CCC255EC540279BA6080364` | [`packaging/keys/mosh-rs-release-v4.asc`](../packaging/keys/mosh-rs-release-v4.asc) |
| v6 | `6FBB59C027DEDC6FE7FA0DE4E9B652CA7AF1AC13176F1280EC7258215D421D36` | [`packaging/keys/mosh-rs-release-v6.asc`](../packaging/keys/mosh-rs-release-v6.asc) |

Both carry the user ID `mosh-rs release signing key`, can only sign, and expire on 2029-12-14.
Both keys are on the keyserver pgpkeys.eu.
The v4 key can be downloaded from it; the v6 key is listed in its index, but the server's download request (`op=get`) answered 404 for it on 2026-12-15, so take the v6 public key from this repository.
The private keys are kept on the maintainer's own machine and are never given to GitHub, so a signature cannot be made by GitHub or by a release workflow.

## Verifying a download

Get the public key from a clone of this repository, or from the raw file URL, and compare its fingerprint with the table above.

With GnuPG:

```sh
gpg --import packaging/keys/mosh-rs-release-v4.asc
gpg --verify mosh-rs-v0.1.5-x86_64-unknown-linux-musl.tar.gz.sig mosh-rs-v0.1.5-x86_64-unknown-linux-musl.tar.gz
```

GnuPG prints `Good signature` and the fingerprint; it also warns that the key is not certified, which only means you have not marked it as trusted yourself.

With Sequoia (`sqv`), which exits 0 and prints the fingerprint only when the signature is good:

```sh
sqv --keyring packaging/keys/mosh-rs-release-v4.asc --signature-file mosh-rs-v0.1.5-x86_64-unknown-linux-musl.tar.gz.sig mosh-rs-v0.1.5-x86_64-unknown-linux-musl.tar.gz
sqv --keyring packaging/keys/mosh-rs-release-v6.asc --signature-file mosh-rs-v0.1.5-x86_64-unknown-linux-musl.tar.gz.v6.sig mosh-rs-v0.1.5-x86_64-unknown-linux-musl.tar.gz
```

GnuPG cannot read the v6 key or its signatures.

## The signed source archive

GitHub builds the "Source code" archives of a tag on request, so they cannot carry a signature.
Each signed release therefore has `mosh-rs-<version>-source.tar.gz`, made with `git archive` from the tag, with its `.sha256`, `.sig` and `.v6.sig`.
It unpacks into `mosh-rs-<version>/`, like GitHub's archive.
Packages that build from source and check a signature should use this file.

## How a release is signed (maintainer)

After the Release workflow has published a tag, run on the machine that holds the keys:

```sh
scripts/sign-release.sh v0.1.6
```

The script downloads the release's assets, checks each one against its `.sha256`, packs the source archive, signs every file with both keys, verifies every signature against the public keys in `packaging/keys/`, and uploads the signatures.
`--no-upload` writes them to `target/signatures-<tag>/` instead.
It reads the private keys from `~/.local/share/mosh-rs-signing/` (`v4.key.pgp`, `v6.key.pgp`), or from the folder named by `MOSH_RS_SIGNING_DIR`.
It needs `sq` 1.4 or later built against OpenSSL 3.5 or later, because the Nettle backend has no ML-DSA: `OPENSSL_DIR=<prefix of OpenSSL 3.5> cargo install sequoia-sq --locked --no-default-features --features crypto-openssl`.

A release that has not been signed yet has no `.sig` files; nothing else about it changes.

## How the keys were made

```sh
sq key generate --own-key --without-password --profile=rfc4880 --cipher-suite=cv25519 --cannot-encrypt --cannot-authenticate --name "mosh-rs release signing key" --output v4.key.pgp --rev-cert v4.rev
sq key generate --own-key --without-password --profile=rfc9580 --cipher-suite=mldsa87-ed448 --cannot-encrypt --cannot-authenticate --name "mosh-rs release signing key" --output v6.key.pgp --rev-cert v6.rev
sq key delete --cert-file v4.key.pgp --output v4.cert.asc
```

The `.rev` files are revocation certificates.
If a private key is lost or stolen, its revocation certificate is published here and on the keyservers, and a new key is announced in this file and in the release notes.
