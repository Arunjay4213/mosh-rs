# Installing mosh-rs

Binaries and packages are attached to the [v0.2.0 release](https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.2.0), each archive with a `.sha256` file next to it for checking the download.
From v0.1.5 on, every file also has two OpenPGP signatures (`.sig` and `.v6.sig`) made with keys that GitHub never holds; [docs/SIGNING.md](SIGNING.md) has the fingerprints and the commands to verify a download.

## Homebrew (macOS, Linux)

```sh
brew install Arunjay4213/mosh-rs/mosh-rs
```

The [tap](https://github.com/Arunjay4213/homebrew-mosh-rs) installs the programs from the release archives.
It conflicts with the `mosh` formula, which installs the same three programs; if you have that, run `brew unlink mosh` first.

## winget and Scoop (Windows)

```powershell
winget install Arunjay4213.mosh-rs
```

or, with [Scoop](https://scoop.sh):

```powershell
scoop bucket add mosh-rs https://github.com/Arunjay4213/scoop-mosh-rs
scoop install mosh-rs
```

The [bucket](https://github.com/Arunjay4213/scoop-mosh-rs) installs `mosh.exe` and `mosh-client.exe` from the release zip, the native ARM64 build on Windows on Arm.
New versions reach winget after Microsoft has reviewed them, so it can be behind the latest release for a few days.

## Debian and Ubuntu (.deb)

Download the package for your CPU and install it with apt, which also installs `openssh-client` if it is missing:

```sh
v=0.2.0; a=$(dpkg --print-architecture)   # amd64, arm64 or armhf
curl -LO https://github.com/Arunjay4213/mosh-rs/releases/download/v$v/mosh-rs_$v-1_$a.deb
sudo apt install ./mosh-rs_$v-1_$a.deb
mosh --version   # first line: mosh-rs 0.2.0 [build 0.2.0]
man mosh
```

The `armhf` package is for Debian or Ubuntu armhf and for 32-bit Raspberry Pi OS on any Raspberry Pi, also the 1, Zero and Zero W (the v0.1.5 package did not run on those three).

The package is named `mosh-rs` and conflicts with the distribution's `mosh` package, because both install `/usr/bin/mosh`, `mosh-client`, `mosh-server` and their man pages.
If `mosh` is installed, apt asks before it removes it, and `dpkg -i` refuses with "conflicting packages".
Remove the package with `sudo apt remove mosh-rs`.
The package is not in an apt repository yet, so `apt upgrade` does not update it; install the next release's file the same way.

## Fedora and RHEL (.rpm)

On Fedora 43 and later, the [COPR repository](https://copr.fedorainfracloud.org/coprs/arunjay4213/mosh-rs/) has packages for x86_64 and aarch64, built from the tagged source with Fedora's Rust, and `dnf upgrade` picks up new releases:

```sh
sudo dnf copr enable arunjay4213/mosh-rs
sudo dnf install mosh-rs
```

Without the repository, dnf installs the release package straight from its URL (use `aarch64` in place of `x86_64` on arm64):

```sh
sudo dnf install https://github.com/Arunjay4213/mosh-rs/releases/download/v0.2.0/mosh-rs-0.2.0-1.x86_64.rpm
```

As with the `.deb`, the package is named `mosh-rs` and conflicts with the distribution's `mosh`; if that is installed, dnf stops with "conflicts with mosh" until you remove it (`sudo dnf remove mosh`).
Remove mosh-rs with `sudo dnf remove mosh-rs`.

## Arch Linux (AUR)

Velocifyer maintains the community package [`mosh-rs`](https://aur.archlinux.org/packages/mosh-rs) in the AUR, which builds mosh-rs from the release source.
Install it with your AUR helper, or with `git clone https://aur.archlinux.org/mosh-rs.git && cd mosh-rs && makepkg -si`.
It is maintained outside this project, so it can lag behind the latest release.

## Install script (Linux and macOS)

[`scripts/install.sh`](../scripts/install.sh) installs the static release archive for your OS and CPU; read it before you run it:

```sh
curl -fsSL https://raw.githubusercontent.com/Arunjay4213/mosh-rs/main/scripts/install.sh | sh
```

It downloads the latest release's archive and its `.sha256`, and stops before installing anything if a download or the checksum check fails.
It installs the three programs into `/usr/local/bin`, using sudo when that is needed and available, and otherwise into `~/.local/bin`, with the man pages and the bash completion under the same prefix.
It never asks questions, so it works through the pipe, and it leaves a distribution's `mosh` in `/usr/bin` alone (`/usr/local/bin` comes first on `PATH`).
It needs `curl` or `wget`, `tar`, and `sha256sum` or `shasum`.
It has been tested on Ubuntu, Debian, Fedora and Alpine Linux (x86_64, arm64 and 32-bit ARM); the macOS path has not been tested yet.

Options go after `sh -s --`:

```sh
curl -fsSL https://raw.githubusercontent.com/Arunjay4213/mosh-rs/main/scripts/install.sh | sh -s -- --version v0.2.0
curl -fsSL https://raw.githubusercontent.com/Arunjay4213/mosh-rs/main/scripts/install.sh | sh -s -- --uninstall
```

`--version` installs a given release (the `MOSH_RS_VERSION` environment variable works too), `--uninstall` removes what the script installed, and `--help` lists the options.

## Linux archives

The archives hold static binaries of the three programs.
There are builds for x86_64, for 64-bit ARM (aarch64, arm64), for 32-bit ARMv7 (`armv7-unknown-linux-musleabihf`: ARMv7 or later, such as 32-bit Raspberry Pi OS on a Raspberry Pi 2 or newer), and for 32-bit ARMv6 (`arm-unknown-linux-musleabihf`: Raspberry Pi 1, Zero and Zero W, from v0.1.6 on).
On other CPUs, build from source [with cargo](#with-cargo).

The commands below pick the archive from `uname -m` and stop at the first step that fails:

```sh
v=v0.2.0; m=$(uname -m)
case $m in x86_64 | aarch64) t=$m-unknown-linux-musl ;; armv7l | armv8l) t=armv7-unknown-linux-musleabihf ;; armv6l) t=arm-unknown-linux-musleabihf ;; *) t=; echo "no mosh-rs build for $m" ;; esac
[ -n "$t" ] &&
curl -fLO https://github.com/Arunjay4213/mosh-rs/releases/download/$v/mosh-rs-$v-$t.tar.gz &&
curl -fLO https://github.com/Arunjay4213/mosh-rs/releases/download/$v/mosh-rs-$v-$t.tar.gz.sha256 &&
sha256sum -c mosh-rs-$v-$t.tar.gz.sha256 &&
tar xzf mosh-rs-$v-$t.tar.gz &&
sudo install mosh-rs-$v-$t/mosh mosh-rs-$v-$t/mosh-client mosh-rs-$v-$t/mosh-server /usr/local/bin/ &&
mosh --version   # first line: mosh-rs 0.2.0 [build 0.2.0]
```

The archives also hold the man pages in `man/` and the bash completion in `bash-completion/mosh`.
Install them with `sudo install -m 644 mosh-rs-$v-$t/man/*.1 /usr/local/share/man/man1/` and `sudo install -m 644 mosh-rs-$v-$t/bash-completion/mosh /usr/local/share/bash-completion/completions/`.

If you don't have sudo, install the programs into a directory you own that is on your `PATH`, such as `~/.local/bin`.
On a remote host, a mosh-rs 0.2 client finds `mosh-server` in `~/.local/bin`, `/usr/local/bin` and `/opt/homebrew/bin` even when ssh's `PATH` does not include them (it does not include `~/.local/bin`, and on macOS not `/usr/local/bin`).
A mosh 1.4.0 client does not, and fails with "mosh-server: command not found"; give it the path: `mosh --server=~/.local/bin/mosh-server host`.

## macOS (Apple silicon and Intel)

The commands stop at the first step that fails:

```sh
v=v0.2.0; t=aarch64-apple-darwin   # Intel Macs: t=x86_64-apple-darwin
curl -fLO https://github.com/Arunjay4213/mosh-rs/releases/download/$v/mosh-rs-$v-$t.tar.gz &&
curl -fLO https://github.com/Arunjay4213/mosh-rs/releases/download/$v/mosh-rs-$v-$t.tar.gz.sha256 &&
shasum -a 256 -c mosh-rs-$v-$t.tar.gz.sha256 &&
tar xzf mosh-rs-$v-$t.tar.gz &&
sudo install mosh-rs-$v-$t/mosh mosh-rs-$v-$t/mosh-client mosh-rs-$v-$t/mosh-server /usr/local/bin/ &&
mosh --version   # first line: mosh-rs 0.2.0 [build 0.2.0]
```

The v0.1.0 `mosh` cannot connect from macOS; v0.1.1 fixed that and was used for a real session from an Apple silicon Mac to a Linux server ([INTERVENTIONS.md](../INTERVENTIONS.md)).

## Windows (x86_64 and ARM64)

The hand tests in [Windows](USAGE.md#windows) were run with the x86_64 build; the native ARM64 build was used for the 0.2 session tests.

In PowerShell, download the zip and its checksum, compare the hashes, and unzip.
A failed download or a wrong hash stops the commands before the zip is unpacked:

```powershell
$ErrorActionPreference = "Stop"
$f = "mosh-rs-v0.2.0-x86_64-pc-windows-msvc"   # Windows on Arm: mosh-rs-v0.2.0-aarch64-pc-windows-msvc
Invoke-WebRequest "https://github.com/Arunjay4213/mosh-rs/releases/download/v0.2.0/$f.zip" -OutFile "$f.zip"
Invoke-WebRequest "https://github.com/Arunjay4213/mosh-rs/releases/download/v0.2.0/$f.zip.sha256" -OutFile "$f.zip.sha256"
if ((Get-FileHash "$f.zip" -Algorithm SHA256).Hash.ToLower() -ne (Get-Content "$f.zip.sha256").Split(" ")[0]) { throw "checksum mismatch for $f.zip" }
Expand-Archive "$f.zip" -DestinationPath .
cd $f
.\mosh.exe --version   # first line: mosh-rs 0.2.0 [build 0.2.0]
```

The zip unpacks into a folder that holds `mosh.exe` and `mosh-client.exe`.
Keep the two together, because `mosh.exe` starts the `mosh-client.exe` next to it.
In Windows Terminal, run `.\mosh.exe user@host` from that folder, or add the folder to your `PATH` and run `mosh user@host`.
Type the escape key Ctrl-^ as Ctrl+6.

## With cargo

The package is on crates.io as [`mosh`](https://crates.io/crates/mosh).
With Rust 1.89 or later, this builds it and installs the three programs into `~/.cargo/bin`.
Rust links through the system C toolchain, and the build compiles zlib from C source, so you also need a C compiler: `cc` from `build-essential` on Debian and Ubuntu, `gcc` on Fedora, the Xcode Command Line Tools on macOS, or the Visual Studio C++ build tools on Windows.

```sh
cargo install --locked mosh
```

Do not run `cargo install mosh-rs`: the crate named `mosh-rs` on crates.io is an unrelated project.

To build a specific commit, use `cargo install --locked --git https://github.com/Arunjay4213/mosh-rs --tag v0.2.0 mosh`.
On Windows the installed `mosh-server.exe` only prints that the server is not supported there (see [Windows](USAGE.md#windows)).

[cargo-binstall](https://github.com/cargo-bins/cargo-binstall) installs the pre-built release binaries instead of compiling them:

```sh
cargo binstall mosh
```

It downloads the release archive for your platform from this repository's releases page and installs its programs into `~/.cargo/bin`.

## Android (Termux)

mosh-rs builds and runs inside [Termux](https://termux.dev) on Android.
Install Rust and ssh from Termux's packages, then build mosh-rs with cargo:

```sh
pkg install rust openssh
cargo install --locked mosh
```

Termux's `rust` package brings the toolchain cargo links with, and the build uses Termux's zlib instead of compiling one.
Put `~/.cargo/bin` first on `PATH`, before Termux's own `mosh` package (for example `export PATH=$HOME/.cargo/bin:$PATH` in `~/.bashrc`), then connect with `mosh user@host` as on Linux.
`mosh-server` also runs in Termux, but Android keeps no login records, so it never shows mosh's "detached Mosh session" warning.

## From source

Build on Linux or macOS with Rust 1.89 or later (the minimum, `rust-version` in `Cargo.toml`):

```sh
git clone https://github.com/Arunjay4213/mosh-rs
cd mosh-rs
cargo build --release
# binaries: target/release/mosh, target/release/mosh-client, target/release/mosh-server
```

To build the Windows client, see [Building for Windows](ARCHITECTURE.md#building-for-windows).
