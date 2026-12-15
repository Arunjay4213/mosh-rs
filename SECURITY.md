# Security policy

## Supported versions

mosh-rs is a young project (v0.1, first released as v0.1.0) and has had no independent security audit.

| Version | Supported |
| --- | --- |
| 0.1.x | yes |

## Reporting a vulnerability

Please do not open a public issue, discussion, or pull request for a security problem.

Report it privately through GitHub private vulnerability reporting, which is enabled for this repository:

1. Go to the repository's [Security tab](https://github.com/Arunjay4213/mosh-rs/security).
2. Click **Report a vulnerability**, or open the [report form](https://github.com/Arunjay4213/mosh-rs/security/advisories/new) directly.
3. Describe the issue, the affected version or commit, and steps to reproduce.

Only you and the maintainers can see the report.

We aim to acknowledge every report within 72 hours, and to agree on a fix and disclosure date with you after that.
You will be credited in the release notes unless you ask not to be.

## Verifying releases

Release files are signed with two OpenPGP keys whose private halves stay on the maintainer's machine.
The fingerprints, the public keys and the commands to verify a download are in [docs/SIGNING.md](docs/SIGNING.md).

## Cryptography

mosh-rs uses AES-128 in OCB3 mode (RFC 7253), ported from mosh master (decd9b7, March 2026) and wire-compatible with mosh 1.4.0, so that it interoperates with existing `mosh-server` and `mosh-client` installs.
The key, nonce layout, and packet format must match upstream exactly, and this is checked byte for byte against upstream's own code by the `ref-crypto` oracle.
Any difference between mosh-rs and upstream in key handling, nonce construction, encryption, authentication, or replay handling is treated as a vulnerability by definition, even if it looks harmless.

## Scope

In scope: the `mosh`, `mosh-client`, and `mosh-server` programs built from this repository.
Vulnerabilities in upstream mosh's protocol design itself affect upstream too; please also report those to the mosh maintainers through [mosh.org](https://mosh.org).
