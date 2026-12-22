# Packaging

This file describes how mosh-rs is packaged, how each package is tested, the plan for an apt repository that updates itself, and the Fedora COPR repository that the release workflow submits to.
[INSTALL.md](INSTALL.md) is the user-facing side of the same thing.

## What a release ships

`.github/workflows/release.yml` builds every asset on GitHub's runners and uploads it to the GitHub release when a `v*` tag is pushed.
A manual run (`gh workflow run release.yml --ref <branch>`) builds and tests the same things and keeps them as workflow artifacts; every step that publishes checks for a tag first.
The release body is `packaging/release-notes-head.md` (an intro line and an install table, with `@VERSION@` filled in) followed by the CHANGELOG.md section for the version, made by `scripts/release-notes.sh VERSION`.
The workflow writes it first and fails before building anything if CHANGELOG.md has no `## [VERSION]` section for the tag; a manual run keeps it as the `release-notes` artifact.
So before tagging, move the `[Unreleased]` entries under a new `## [VERSION] - DATE` heading.

| Asset | Built on | Contents |
| --- | --- | --- |
| `mosh-rs-v<ver>-x86_64-unknown-linux-musl.tar.gz` | ubuntu-latest | static `mosh`, `mosh-client`, `mosh-server`, `man/*.1`, `bash-completion/mosh`, LICENSE, README.md |
| `mosh-rs-v<ver>-aarch64-unknown-linux-musl.tar.gz` | ubuntu-latest (cross) | the same |
| `mosh-rs-v<ver>-armv7-unknown-linux-musleabihf.tar.gz` | ubuntu-latest (cross) | the same, for 32-bit ARM (ARMv7 and later with hard float) |
| `mosh-rs-v<ver>-arm-unknown-linux-musleabihf.tar.gz` | ubuntu-latest (cross) | the same, for 32-bit ARMv6 with VFPv2 hard float (Raspberry Pi 1, Zero, Zero W) and every later 32-bit ARM CPU |
| `mosh-rs-v<ver>-aarch64-apple-darwin.tar.gz` | macos-latest | the same, for Apple silicon |
| `mosh-rs-v<ver>-x86_64-apple-darwin.tar.gz` | macos-15-intel | the same, for Intel Macs |
| `mosh-rs-v<ver>-x86_64-pc-windows-msvc.zip` | windows-latest | `mosh.exe`, `mosh-client.exe`, LICENSE, README.md |
| `mosh-rs-v<ver>-aarch64-pc-windows-msvc.zip` | windows-11-arm | the same, native ARM64 |
| `mosh-rs_<ver>-1_amd64.deb`, `mosh-rs_<ver>-1_arm64.deb` | ubuntu-24.04, ubuntu-24.04-arm | the Linux archive's files under `/usr` |
| `mosh-rs_<ver>-1_armhf.deb` | ubuntu-24.04 (tested under qemu-arm) | the same, from the ARMv6 archive (from v0.1.6; v0.1.5's is from the armv7 archive) |
| `mosh-rs-<ver>-1.x86_64.rpm`, `mosh-rs-<ver>-1.aarch64.rpm` | ubuntu-24.04, ubuntu-24.04-arm | the same |

Every asset has a `.sha256` file next to it.
After the workflow has published a release, the maintainer signs it with `scripts/sign-release.sh <tag>`, which adds a `.sig` and a `.v6.sig` for every asset and a signed `mosh-rs-<version>-source.tar.gz` ([SIGNING.md](SIGNING.md)).
The signing is done by hand on purpose: the private keys are not in GitHub, so the workflow cannot do it.
Each archive unpacks into a folder with the archive's name.
The Windows executables link the C runtime statically (`.cargo/config.toml`), so they need no Visual C++ redistributable.

## The .deb and .rpm

`scripts/build-linux-packages.sh ARCHIVE_DIR VERSION OUT_DIR` turns an extracted Linux archive into both packages with [nfpm](https://nfpm.goreleaser.com) and `packaging/nfpm.yaml`.
nfpm was chosen over cargo-deb plus cargo-generate-rpm because one tool and one config file make both formats for both CPUs from the already built static binaries, with no Rust toolchain, no cross-architecture `strip` or `dpkg-shlibdeps`, and nothing to rebuild.
The packages hold exactly the binaries that the tarballs hold and that were smoke-tested.

Name and conflicts:

- The package is `mosh-rs`, not `mosh`, so the distribution's `mosh` is never upgraded to it or from it by accident.
- Both install `/usr/bin/mosh`, `mosh-client`, `mosh-server`, their man pages and the bash completion, so `mosh-rs` declares `Conflicts: mosh`.
  With the distribution's `mosh` installed, `apt install ./mosh-rs_*.deb` lists `mosh` under "will be REMOVED" and asks first, `dpkg -i` stops with "conflicting packages - not installing mosh-rs", and `dnf install` stops with "conflicts with mosh" and suggests `--allowerasing`.
  In each case the installed `mosh` keeps working and `dpkg --audit` is clean.
- There is deliberately no `Replaces` (deb) or `Obsoletes` (rpm), because those let the package manager remove or replace the distribution's `mosh` without asking.
- `Provides: mosh` lets anything that depends on `mosh` accept `mosh-rs`.
- `Recommends: openssh-client` (deb) or `openssh-clients` (rpm), because the `mosh` launcher runs `ssh`; a server-only install can skip it.

The man pages in `man/` are upstream's (master decd9b7) with minimal changes: a line saying the page describes mosh-rs, the `--scrollback` options of `mosh` and `mosh-server`, the other options and commands that only mosh-rs has (`mosh --ls`, `--attach`, `--kill`, `--notify`, `--notify-command`, `--keyboard`, `--install-server`, `--relay` and `--relay-server`; `mosh-server ls`, `attach`, `kill` and `relay`) with their environment variables, `MOSH_SCROLLBACK`, utmp entries written through the utempter helper program instead of the library, no Perl IPv6 modules, and the bug address set to this repository's issues.
The packages install them gzipped under `/usr/share/man/man1`, and the tarballs ship them in `man/`.
The bash completion in `conf/bash-completion/completions/mosh` is upstream's with mosh-rs's own options added; the packages install it as `/usr/share/bash-completion/completions/mosh`, the tarballs ship it as `bash-completion/mosh`, and the Homebrew formula installs it with `bash_completion.install`.

## 32-bit ARM

There are two 32-bit ARM targets, both static musl builds with hard float:

- `armv7-unknown-linux-musleabihf` (ARMv7 and later), released from v0.1.5 as a static archive.
- `arm-unknown-linux-musleabihf` (ARMv6 with VFPv2: the ARM1176 of the Raspberry Pi 1, Zero and Zero W), released from v0.1.6 as a static archive. Its binaries also run on every ARMv7 and ARMv8 CPU.

The `armhf` .deb is built from the ARMv6 archive from v0.1.6 (v0.1.5's held the armv7 binaries).
The reason is that `armhf` means two different CPUs: Debian and Ubuntu armhf target ARMv7, but 32-bit Raspberry Pi OS (Raspbian) labels its ARMv6 userland `armhf` too, so it runs on every Pi.
An armhf .deb with ARMv7 binaries installs on a Pi 1 or Zero and then stops with "Illegal instruction"; one with ARMv6 binaries works on all of these systems.
`scripts/build-linux-packages.sh` refuses the armv7 archive for the .deb, and refuses any binary whose `Tag_CPU_arch` (the highest architecture of any object the linker put into it, Rust and C zlib alike) is not `v6`.
There is no .rpm, because Fedora and RHEL no longer support 32-bit ARM.
A Pi running 32-bit Raspberry Pi OS with a 64-bit kernel (`uname -m` says `aarch64`) can use either the armhf .deb or the aarch64 archive.

Cost of ARMv6 code on newer CPUs: ARMv6 has no `dmb` instruction, so a Rust atomic fence compiles to the CP15 barrier `mcr p15, 0, r0, c7, c10, 5` (407 of them in mosh-server, against 3 in the armv7 build).
A 32-bit ARM kernel runs it as a normal instruction, so on a Pi 1 or Zero, or a Pi 2 or 3 with a 32-bit kernel, there is no cost.
A 64-bit ARM kernel (arm64) running 32-bit programs traps it and emulates it by default (`/proc/sys/abi/cp15_barrier` = 1), and logs a rate-limited "uses deprecated CP15 Barrier instruction" kernel message.
Measured on devbox (Graviton3, arm64 kernel) with `bench --only seq --rust-dir` (5 runs each, `seq 1 100000` on loopback): ARMv6 172 ms against ARMv7 133 ms with emulation, and 131 ms against 133 ms with `sysctl abi.cp15_barrier=2` (the CPU runs the barrier itself).
So the ARMv6 build is about 30% slower only for bulk output on a 64-bit kernel; typing and normal sessions are not affected noticeably.
On such a system the armv7 archive (or the aarch64 one, when the userland allows it) avoids the cost, and `sudo sysctl abi.cp15_barrier=2` removes it for every 32-bit program.
The armv7 archive is kept for that reason.

The static `mosh-server` reads the utmp file with glibc's armhf `struct utmpx` layout (PLAN.md 9.15), which is the same 384-byte record as on x86_64, so the detached-session warning works as with upstream.
The release workflow builds both archives with `cross` and tests the .deb on the x86_64 runner under qemu-arm (`docker/setup-qemu-action`), in `linux/arm/v7` Ubuntu 24.04 and Debian 12 containers and a `linux/arm/v6` Raspberry Pi OS (Raspbian 12) container (`balenalib/raspberry-pi-debian:bookworm`).
That qemu emulates a recent CPU, so before the container tests the job also runs the ARMv6 binaries under `qemu-arm -cpu arm1176` (the Pi 1 and Zero CPU), where any ARMv7-only instruction stops them with SIGILL: `--version`, `mosh-client -c`, and a loopback session.
The utmp record of glibc on Raspbian (ARMv6, glibc 2.36-9+rpi1) is the same 384-byte layout as on armhf Debian (PLAN.md 9.15).
On a 64-bit ARM machine whose CPU still runs 32-bit code (devbox, a Graviton3), `linux/arm/v6` and `linux/arm/v7` containers and both builds run natively without qemu, and `.cargo/config.toml` links both targets with `rust-lld`, so linking needs no ARM gcc; compiling the bundled zlib does, and `.cargo/config.toml` names apt's `arm-linux-gnueabihf-gcc` for it (package `gcc-arm-linux-gnueabihf`).
That compiler defaults to ARMv7 Thumb-2, but cc-rs passes `-march=armv6 -marm -mfpu=vfp` for the ARMv6 target, so the zlib objects are ARMv6 (`readelf -A`: `Tag_CPU_arch: v6`, `Tag_FP_arch: VFPv2`).
To run the ARMv6 binaries on the Pi Zero's CPU there, use `qemu-arm -cpu arm1176` from apt's `qemu-user`.

## How the packages are tested

`scripts/test-linux-packages.sh PKG_DIR [IMAGE...]` runs in the Release workflow on an x86_64 and an arm64 runner, so each package is tested on its own CPU, and with `PKGTEST_ARCH=armhf` under qemu-arm on the x86_64 runner.
For each of `ubuntu:24.04`, `debian:12` and `fedora:latest` (for armhf `arm32v7/ubuntu:24.04`, `arm32v7/debian:12` and `balenalib/raspberry-pi-debian:bookworm`) it does four things in containers on a private docker network:

1. Install the package file with apt or dnf in a clean container, then run `mosh --version`, `mosh-server --version`, `mosh-client -c`, `man mosh` and `man mosh-server`, and load the bash completion.
2. Start a second container with the package and sshd, and run `mosh --scrollback` from the first one over ssh; the remote command prints `mosh-server --version`, which must reach the client's terminal history, and mosh must exit 0.
3. Remove the package and check that none of its files remain.
4. In a fresh container with the distribution's `mosh` installed, try to install `mosh-rs` and check that it is refused, `mosh` still runs, and the package database is consistent.

Installs of test dependencies are retried up to three times with fresh metadata, because a Fedora mirror served metadata that failed its checksum during the first dry run.
The script removes its containers and network when it exits.
It needs only docker, so it also runs on a developer machine: `scripts/test-linux-packages.sh <dir with the packages>` (add `PKGTEST_ARCH=armhf` for the armhf .deb).

## Homebrew tap and Scoop bucket

The formula and manifest are generated from `packaging/homebrew/mosh-rs.rb` and `packaging/scoop/mosh-rs.json` by `scripts/update-tap-bucket.sh VERSION SHA_DIR TAP_DIR BUCKET_DIR`, which fills in the version and the hashes from the release's `.sha256` files.
Change those templates, not the files in the tap and bucket repositories, because the next release overwrites them.

The `tap-and-bucket` job in `release.yml` runs after every asset is uploaded, only for a tag, and pushes the result to [homebrew-mosh-rs](https://github.com/Arunjay4213/homebrew-mosh-rs) and [scoop-mosh-rs](https://github.com/Arunjay4213/scoop-mosh-rs).
It needs the secret `PACKAGE_REPOS_TOKEN`: a fine-grained personal access token, resource owner Arunjay4213, repository access "Only select repositories" with those two repositories, permission "Contents: Read and write".
Without the secret the job prints a notice and succeeds, so the release itself is unaffected.

## cargo binstall

`[package.metadata.binstall]` in `crates/mosh/Cargo.toml` points cargo-binstall at the release archives.
binstall reads that metadata from crates.io, so `cargo binstall mosh` uses the archives from the first version published with it.
The Windows zip has no `mosh-server`, and binstall skips a missing binary only if it has `required-features`, so `mosh-server` requires the `server` feature, which is on by default.
To check the metadata before a release, against the current release's assets: `cargo binstall --strategies crate-meta-data --manifest-path crates/mosh/Cargo.toml mosh` (add `--targets x86_64-pc-windows-msvc` to check the zip layout from Linux).

## AUR

[`mosh-rs`](https://aur.archlinux.org/packages/mosh-rs) in the AUR is a community package maintained by Velocifyer, currently at version 0.1.5.

## Plan: an apt repository

Today a `.deb` user installs each release by hand, and `apt upgrade` does not see new versions.
A signed apt repository fixes that.
Because the binaries are static, one repository serves every Debian and Ubuntu release on amd64, arm64 and armhf.

### Option A: a signed repository on GitHub Pages (recommended)

Free, no third party, and the release workflow updates it.

What Arunjay does once:

1. Create a public repository `Arunjay4213/apt` (an empty `main` branch), and turn on Pages for it (Settings, Pages, "Deploy from a branch", `main`, `/`).
2. Make a signing key on a trusted machine, with no passphrase, used only for this repository:
   `gpg --batch --quick-gen-key "mosh-rs apt repository <79047171+Arunjay4213@users.noreply.github.com>" rsa4096 sign 3y`
3. Add the private key as the mosh-rs Actions secret `APT_SIGNING_KEY`: `gpg --armor --export-secret-keys <fingerprint> | gh secret set APT_SIGNING_KEY -R Arunjay4213/mosh-rs`.
   Keep an offline backup of the key; losing it means every user must re-import a new key.
4. Add `Arunjay4213/apt` to the repositories of the `PACKAGE_REPOS_TOKEN` token (Contents: Read and write).

What the workflow does for each tag (a new job after `linux-packages`, skipped when `APT_SIGNING_KEY` is absent):

1. Clone `Arunjay4213/apt` with `PACKAGE_REPOS_TOKEN`, copy the three new `.deb` files into `pool/main/m/mosh-rs/`.
2. For each of `amd64`, `arm64` and `armhf`: `apt-ftparchive --arch <arch> packages pool > dists/stable/main/binary-<arch>/Packages`, then `gzip -9k` it.
3. `apt-ftparchive -o APT::FTPArchive::Release::Origin=mosh-rs -o APT::FTPArchive::Release::Suite=stable -o APT::FTPArchive::Release::Codename=stable -o APT::FTPArchive::Release::Architectures="amd64 arm64 armhf" -o APT::FTPArchive::Release::Components=main release dists/stable > dists/stable/Release`.
4. Import the key and sign: `gpg --clearsign -o dists/stable/InRelease dists/stable/Release` and `gpg -abs -o dists/stable/Release.gpg dists/stable/Release`; export the public key to `mosh-rs.gpg` (`gpg --export`, binary).
5. Commit and push; Pages serves it at `https://arunjay4213.github.io/apt/`.
6. Test it like the packages: in clean `ubuntu:24.04` and `debian:12` containers, add the repository, `apt-get update`, `apt-get install mosh-rs`, `mosh --version`.

What users run:

```sh
sudo install -d /etc/apt/keyrings
curl -fsSL https://arunjay4213.github.io/apt/mosh-rs.gpg | sudo tee /etc/apt/keyrings/mosh-rs.gpg > /dev/null
echo "deb [signed-by=/etc/apt/keyrings/mosh-rs.gpg] https://arunjay4213.github.io/apt stable main" | sudo tee /etc/apt/sources.list.d/mosh-rs.list
sudo apt update && sudo apt install mosh-rs
```

Limits: a Pages site should stay under 1 GB and has a soft limit of 100 GB of transfer a month.
Each release adds about 3 MB of packages, so keep the last few versions in `pool/` and delete older ones.

### Option B: Cloudsmith open-source hosting

[Cloudsmith's open-source policy](https://docs.cloudsmith.com/resources/open-source-hosting-policy) gives open-source repositories at least 50 GB of storage and 200 GB of delivery a month, with no advance approval.
It hosts both apt and rpm repositories, signs them with a key it manages, and keeps download statistics.
It requires a Cloudsmith account, a repository created with "Open source" visibility and the project's SPDX license, and a visible credit to Cloudsmith (a badge or link) in the README.
The workflow would upload with `cloudsmith push deb arunjay4213/mosh-rs/any-distro/any-version <file>` (and `push rpm ... any-distro/any-version`) using a secret `CLOUDSMITH_API_KEY`.
Users would run Cloudsmith's setup script for the repository, then `apt install mosh-rs` or `dnf install mosh-rs`.
The cost is a dependency on a company's free tier and the required attribution.

packagecloud has a general free plan (2 GB storage, 10 GB bandwidth a month at the time of writing) but no published open-source plan, so it is the weakest of the three.

## Fedora COPR repository (issue #58)

[COPR](https://copr.fedorainfracloud.org) is Fedora's build service for third-party repositories, so it is what Fedora users expect (`dnf copr enable`).
COPR builds from a source RPM, so `packaging/copr/mosh-rs.spec` builds mosh-rs from the tagged source with Fedora's Rust.
The result links Fedora's glibc instead of being static, and is built for every Fedora release and CPU the project enables, including aarch64 (the reporter of #58 runs Fedora on an Apple silicon Mac mini).
The spec has the same package name, files, `Provides` and `Conflicts` as the release `.rpm`.
Source0 is GitHub's tarball of the tag (`archive/refs/tags/v<ver>/mosh-rs-<ver>.tar.gz`), which unpacks into `mosh-rs-<ver>/`, the folder `%autosetup -n` expects.
Both paths of the job's source RPM step (tag and manual run) were run against v0.1.5 in a `fedora:latest` (Fedora 45) container, and each source RPM rebuilt into binary packages there (STATUS.md, 2026-12-14).
The repository is live, and the release workflow's `copr` job submits each tag to it.
These builds are from source, so their `mosh` has no built-in SHA-256 of the `mosh-server` binaries: `--install-server` checks the release's `.sha256` file instead (PLAN.md 13.4).

What the `copr` job in `.github/workflows/release.yml` does:

1. Runs in a `fedora:latest` container after the `build` and `linux-packages` jobs succeeded, and installs `rpm-build rpmdevtools copr-cli git` with dnf.
2. Sets `Version:` in the spec to the tag without its `v` (a manual run uses the version in Cargo.toml).
3. On a tag, `spectool -g -R` downloads the tag's tarball.
   A manual run packs the checked-out commit with `git archive --prefix=mosh-rs-<ver>/` under the same file name instead, because the version in Cargo.toml may not be tagged yet.
   Then `rpmbuild -bs` writes the source RPM, which is kept as the `copr-srpm` workflow artifact.
4. On a tag only, if the Actions secret `COPR_CONFIG` exists, it writes the secret to `~/.config/copr` and runs `copr-cli build arunjay4213/mosh-rs <srpm>`, which waits for every chroot and fails the job if one fails.
   Without the secret it prints a notice and succeeds, so the release stays green.

No other job needs `copr`, so a COPR failure or outage never stops the other jobs or the release notes.
It shows as a red job on the release run, and re-running that job submits again.

What Arunjay did once, on 2026-12-14:

1. Log in at <https://copr.fedorainfracloud.org> with a Fedora account (create one at <https://accounts.fedoraproject.org> if needed).
   The workflow submits to `arunjay4213/mosh-rs`, so the account name must be `arunjay4213`; with another name, change the `copr-cli build` line in the workflow.
2. New project `mosh-rs`: choose the chroots (for example `fedora-43-x86_64`, `fedora-43-aarch64`, `fedora-rawhide-x86_64`, `fedora-rawhide-aarch64`; EPEL works only where its Rust is 1.89 or later), and tick "Enable internet access during builds", because cargo downloads the crates in `%build`.
3. Open <https://copr.fedorainfracloud.org/api/>, save the API configuration it shows as `~/.config/copr`, and store the whole file as the Actions secret:

   ```sh
   gh secret set COPR_CONFIG -R Arunjay4213/mosh-rs < ~/.config/copr
   ```

4. Re-run the `Fedora COPR` job of the latest release run (or wait for the next tag), and check on the COPR project page that every chroot built.
   Then announce it in issue #58 and replace the COPR sentence in the Fedora section of INSTALL.md with the `dnf copr enable` commands below.

The COPR API token expires (the API page shows the date).
After that the job fails at `copr-cli build`; renew the token on the same page and run the `gh secret set` command again.

What users run:

```sh
sudo dnf copr enable arunjay4213/mosh-rs
sudo dnf install mosh-rs
```

A dnf repository on the same GitHub Pages site as Option A (`createrepo_c` plus a signed `repomd.xml`, serving the release `.rpm` files) is the alternative if a Fedora account is not wanted; COPR is preferred because Fedora users already trust and know it.

## What needs Arunjay

| What | Why | Where |
| --- | --- | --- |
| Secret `PACKAGE_REPOS_TOKEN` | The release job pushes the new formula and manifest to the tap and bucket | Fine-grained token; repositories homebrew-mosh-rs and scoop-mosh-rs (plus `apt` for Option A); Contents: Read and write |
| Repository `Arunjay4213/apt`, a signing key, secret `APT_SIGNING_KEY` | Option A apt repository | Steps above |
| Or: a Cloudsmith account and secret `CLOUDSMITH_API_KEY` | Option B | Steps above |
| Run `scripts/sign-release.sh <tag>` after each release, on the machine with the signing keys | The private keys are kept off GitHub, so no workflow can sign (#84) | [SIGNING.md](SIGNING.md) |
| Renew the secret `COPR_CONFIG` before its token expires (current token: 2027-06-13); the Fedora account `arunjay4213` and the COPR project exist since 2026-12-14 | The release workflow's `copr` job submits each tag to COPR (#58); with an expired token the job fails and the tag is not built there | "Fedora COPR repository" above |
