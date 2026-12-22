<div align="center">

<h1>
<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo/logo-dark.svg">
<img src="docs/assets/logo/logo-light.svg" alt="mosh-rs" width="420">
</picture>
</h1>

<p><strong>The mobile shell, rewritten in Rust: wire-compatible with mosh 1.4, with sessions you can come back to, a way through networks that block UDP, a native Windows client and real scrollback.</strong></p>

[![CI](https://github.com/Arunjay4213/mosh-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/Arunjay4213/mosh-rs/actions/workflows/ci.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)
[![MSRV 1.89](https://img.shields.io/badge/MSRV-1.89-orange.svg)](https://blog.rust-lang.org/)
[![GitHub release](https://img.shields.io/github/v/release/Arunjay4213/mosh-rs?include_prereleases)](https://github.com/Arunjay4213/mosh-rs/releases)

<img src="docs/assets/demo.gif" alt="A real mosh-rs session recorded in tmux: the Rust client connects to the Rust server through a UDP proxy, runs uname -a and ls --color, prints seq 1 300 and scrolls back through it in the local terminal history, keeps the session through a 12-second network blackout while the blue &quot;Last contact N seconds ago&quot; bar counts up, catches up, and quits with Ctrl-^ ." width="720">

[Quick start](#quick-start) · [mosh-rs or mosh?](#mosh-rs-or-mosh-14) · [Install](#install) · [Known limitations](#known-limitations) · [Usage](#usage) · [Compatibility](#compatibility) · [How it works](#how-it-works) · [How this was built](#how-this-was-built) · [Contributing](CONTRIBUTING.md)

</div>

> mosh-rs is an independent project.
> It is not affiliated with or endorsed by MIT, Keith Winstein, or the mosh maintainers.
> It is built on their work (see [License and attribution](#license-and-attribution)).

## Quick start

Install mosh-rs on the computer you type on (details and checksums in [Install](#install)):

| Platform | Install |
| --- | --- |
| macOS, Linux with Homebrew | `brew install Arunjay4213/mosh-rs/mosh-rs` |
| Debian, Ubuntu, Fedora, RHEL | the `.deb` or `.rpm` package, see [Debian and Ubuntu](#debian-and-ubuntu-deb) and [Fedora and RHEL](#fedora-and-rhel-rpm) |
| Arch Linux | `yay -S mosh-rs` (community package, see [Arch Linux](#arch-linux-aur)) |
| Other Linux (x86_64, arm64, 32-bit ARM), macOS without Homebrew | `curl -fsSL https://raw.githubusercontent.com/Arunjay4213/mosh-rs/main/scripts/install.sh \| sh`, see [Install script](#install-script-linux-and-macos) |
| Windows | `winget install Arunjay4213.mosh-rs`, or `scoop bucket add mosh-rs https://github.com/Arunjay4213/scoop-mosh-rs` then `scoop install mosh-rs`, see [winget and Scoop](#winget-and-scoop-windows) |
| Anywhere with Rust 1.89 or later and a C compiler | `cargo install --locked mosh` |

The server needs a `mosh-server`, from upstream mosh 1.4 or from mosh-rs.
If a Linux or macOS host has none, mosh-rs offers to install its own for your user.
Some features need mosh-rs on the host too (see [What needs mosh-rs on the server](#what-needs-mosh-rs-on-the-server)).
Then connect as you would with ssh:

```sh
mosh --version   # first line: mosh-rs 0.2.0 [build 0.2.0]
mosh user@host
```

To end the session, type Ctrl-^ (Ctrl+6 on most keyboards) and then `.`.
To leave it running and come back later, type Ctrl-^ and then `d` (needs mosh-rs 0.2 on the server).

## What it is

[mosh](https://mosh.org) is a remote terminal that keeps a session alive through things that drop an ssh connection, such as a switch from Wi-Fi to cellular, a laptop that sleeps overnight, or a link with high latency or packet loss.
It runs over UDP and keeps the client's copy of the screen in sync with the server's instead of streaming bytes.
It also echoes your keystrokes locally before the server answers.

mosh-rs is a Rust port of mosh master (decd9b7, March 2026).
It is wire-compatible with mosh 1.4.0, so it works with the `mosh-server` already installed on your hosts.
With mosh-rs 0.2 on your computer and on the server, you also get this:

- **Sessions stay.** Close the window, shut your computer down or lose it, and the session keeps running on the server.
  `mosh --attach host` comes back to it, also from another computer, without tmux or screen.
  `mosh --ls` lists your sessions, `mosh --kill` ends one, and Ctrl-^ `d` leaves one running ([Sessions](#sessions)).
- **Blocked UDP.** When the server does not answer over UDP, the session runs over ssh by itself and returns to UDP when it can.
  No port has to be opened ([Networks that block UDP](#networks-that-block-udp)).
- **Notifications** from programs on the server reach your terminal.
- **Terminal features:** Shift+Enter and Ctrl+Enter, dim, strikethrough and more underline styles, and an answer for programs that ask for your terminal's colors.
- **Scrollback** in your local terminal's history, if you run `mosh --scrollback` ([Scrollback](#scrollback)).

On a host without `mosh-server`, mosh offers to install it for your user ([Installing the server](#installing-the-server-on-first-connect)).
There is also a native Windows client.
On Linux, each release program is a single static binary.

mosh-rs is a young project: the current release is [v0.2.0](https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.2.0).
[How correctness is checked](#how-correctness-is-checked) describes how it is tested against upstream mosh, and [Known limitations](#known-limitations) lists what is missing or untested.

Found a bug or something that behaves differently from mosh?
Please [open an issue](https://github.com/Arunjay4213/mosh-rs/issues).
mosh-rs collects nothing and sends nothing to its publisher; see the [privacy policy](PRIVACY.md).

## mosh-rs or mosh 1.4?

Both speak the same protocol, so a client of one works with a server of the other.
The mosh-rs column assumes mosh-rs 0.2 on both ends unless it says otherwise.

| | mosh 1.4.0 | mosh-rs |
| --- | --- | --- |
| Protocol | mosh 1.4 | the same, plus optional fields that 1.4 peers ignore |
| You close the window or lose the computer | the session ends, or runs on with no way back to it | it goes on; `mosh --attach` comes back to it |
| A network that blocks UDP | no connection | runs over ssh |
| A host without `mosh-server` | you install it | mosh offers to install it for your user (Linux and macOS hosts) |
| Notifications from programs on the server | not forwarded | passed to your terminal; one that does not support them gets a bell |
| Shift+Enter, Ctrl+Enter, dim, strikethrough, curly and colored underlines | not forwarded | forwarded, if your terminal has them |
| Native Windows client | no (WSL, Cygwin or a browser extension) | yes, `mosh.exe` in Windows Terminal |
| Scrollback in your terminal's history | no ([mosh#122](https://github.com/mobile-shell/mosh/issues/122), open since 2012) | yes, with `mosh --scrollback` and a mosh-rs server |
| Cursor shape (vim's insert-mode bar) | not forwarded ([mosh#352](https://github.com/mobile-shell/mosh/issues/352)) | forwarded, with mosh-rs 0.1.6 or later on both ends |
| Copy to your clipboard from tmux on the server | no ([mosh#637](https://github.com/mobile-shell/mosh/issues/637)) | yes, with a mosh-rs 0.1.6 or later server and any client |
| Install | distribution packages almost everywhere | static binaries, .deb and .rpm, Homebrew tap, Scoop, AUR, crates.io; no distribution packages yet |
| Keystroke latency, output speed, recovery after an outage | baseline | faster in most cases ([comparison](docs/COMPARISON.md)) |
| Memory after a 1-hour session, client / server | 14.3 / 9.9 MiB | 4.1 / 2.5 MiB, measured shortly before v0.1.0 |
| Bytes sent for continuously scrolling output | baseline | 3-4% more, measured shortly before v0.1.5 (OSC 8 hyperlink support from mosh master, which C++ master sends too) |
| Track record | 14 years, widely deployed | v0.2, young, no independent security audit |

Stay with mosh 1.4 if it does what you need and you want the version your distribution ships and maintains.
Try mosh-rs if you want to pick a session up from another computer, if your network blocks UDP, if you connect from Windows, if you miss scrollback, or if you want a single static binary for a host where installing mosh's dependencies is a chore.
The measurements above come from recorded runs in this repository ([Performance](#performance), [docs/BENCHMARKS.md](docs/BENCHMARKS.md)).
None of them was made with 0.2.0.

### What needs mosh-rs on the server

With a stock mosh 1.4 `mosh-server`, a mosh-rs client connects as usual, with these limits:

- **Sessions** need mosh-rs 0.2 on the server; a session that an older server started cannot be listed or attached to.
  With such a server, `--ls`, `--attach` and `--kill` say so and stop.
  Closing the window ends the session, as in mosh, and Ctrl-^ `d` only shows a notice.
- **Running over ssh** needs mosh-rs 0.2 on your computer and, on the host, the `mosh-server` of mosh-rs 0.2 to carry the packets.
  The session itself may run a stock or older server if `--relay-server` names the mosh-rs 0.2 one.
  Without that program, a network that blocks UDP still gives no session, and mosh says why.
- **Notifications, the extended keys, the text styles and color queries** need mosh-rs 0.2 on both ends.
- **Scrollback** needs a mosh-rs server.
  With a stock one, mosh shows a notice and keeps no history.
- **Installing the server** happens only when mosh finds no `mosh-server` on the host.
  A stock server on the host's `PATH` is used instead of a mosh-rs one in `~/.local/bin`, so name the mosh-rs one with `--server`.

A mosh 1.4.0 client can attach to a session of a mosh-rs 0.2 server with `mosh --server='mosh-server attach 2' host`.
Closing that client ends the session.

## Known limitations

- Young project (v0.2) with no independent security audit yet.
- A session you left has no time limit, unless the server sets `MOSH_SERVER_NETWORK_TMOUT`.
  Where logind has `KillUserProcesses=yes`, it ends when you log out of the host; [`man mosh-server`](man/mosh-server.1) shows how to keep it.
- Running over ssh: only the ssh login that starts the session can ask for a password.
  On Linux and macOS, that connection normally stays open for 15 seconds, so a network that blocks UDP from the start needs no second login.
  A connection that mosh opens later needs a key or an agent, and on Windows mosh always opens a new one.
  On a server that is not Linux, `mosh-server relay` cannot check who owns the port, so it can reach other UDP services on that host.
- Windows: there is no job control, so Ctrl-^ Ctrl-Z does not suspend the client; the Ctrl-Z goes to the remote shell (use `fg` there to resume a stopped program).
- `mosh-server` is Unix-only, as in upstream.
- `--bind-server` takes only `ssh` or `any`; the IP address form (`--bind-server=192.0.2.1`) is not supported and stops with "is not supported (use ssh or any)".
- `--l`, `--i` and `--in` are no longer accepted as short forms of `--local` and `--init`.
- `mosh --version` and the programs' `--version` name mosh-rs (`mosh-rs 0.2.0 [build 0.2.0]`), not mosh 1.4.0, so a script that checks for upstream's version string sees a different one.
- Login records (what `who` shows, and the "You have a detached Mosh session" warning at the next login) are written through libutempter's helper program, as upstream does through the library.
  On a server without libutempter's helper (the `libutempter0` package on Debian and Ubuntu, `libutempter` on Fedora and Arch), `mosh-server` writes none, like an upstream `mosh-server` built without utempter.
- An unknown `TERM` falls back to xterm's capabilities, where upstream's client refuses to start.
- Clipboard: a program on the server can write to your local clipboard (OSC 52) if your terminal allows it, up to about 24 KB of text per copy; a longer copy is dropped.
  With mosh 1.4.0 at either end, its limit of about 12 KB applies.
- No X forwarding, port forwarding, or SOCKS; mosh never had them.

## Why a rewrite

mosh is excellent software, and this project exists because of its protocol design.
But its last release, 1.4.0, shipped in October 2022, and as of October 2026 the upstream repository has 170 open issues and 62 open pull requests.
There has never been a native Windows client, and scrollback has been missing from the start.

A port can keep the parts that work (the protocol, the emulator semantics and the prediction behavior) and still add what is missing without forking the protocol.
New features go in additive protobuf fields that existing peers ignore, which is why mixed old and new installs keep working.

## Install

Binaries and packages are attached to the [v0.2.0 release](https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.2.0), each archive with a `.sha256` file next to it for checking the download.
From v0.1.5 on, every file also has two OpenPGP signatures (`.sig` and `.v6.sig`) made with keys that GitHub never holds; [docs/SIGNING.md](docs/SIGNING.md) has the fingerprints and the commands to verify a download.

### Homebrew (macOS, Linux)

```sh
brew install Arunjay4213/mosh-rs/mosh-rs
```

The [tap](https://github.com/Arunjay4213/homebrew-mosh-rs) installs the programs from the release archives.
It conflicts with the `mosh` formula, which installs the same three programs; if you have that, run `brew unlink mosh` first.

### winget and Scoop (Windows)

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

### Debian and Ubuntu (.deb)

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

### Fedora and RHEL (.rpm)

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

### Arch Linux (AUR)

Velocifyer maintains the community package [`mosh-rs`](https://aur.archlinux.org/packages/mosh-rs) in the AUR, which builds mosh-rs from the release source.
Install it with your AUR helper, or with `git clone https://aur.archlinux.org/mosh-rs.git && cd mosh-rs && makepkg -si`.
It is maintained outside this project, so it can lag behind the latest release.

### Install script (Linux and macOS)

[`scripts/install.sh`](scripts/install.sh) installs the static release archive for your OS and CPU; read it before you run it:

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

### Linux archives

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

### macOS (Apple silicon and Intel)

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

The v0.1.0 `mosh` cannot connect from macOS; v0.1.1 fixed that and was used for a real session from an Apple silicon Mac to a Linux server ([INTERVENTIONS.md](INTERVENTIONS.md)).

### Windows (x86_64 and ARM64)

The hand tests in [Windows](#windows) were run with the x86_64 build; the native ARM64 build was used for the 0.2 session tests.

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

### With cargo

The package is on crates.io as [`mosh`](https://crates.io/crates/mosh).
With Rust 1.89 or later, this builds it and installs the three programs into `~/.cargo/bin`.
Rust links through the system C toolchain, and the build compiles zlib from C source, so you also need a C compiler: `cc` from `build-essential` on Debian and Ubuntu, `gcc` on Fedora, the Xcode Command Line Tools on macOS, or the Visual Studio C++ build tools on Windows.

```sh
cargo install --locked mosh
```

Do not run `cargo install mosh-rs`: the crate named `mosh-rs` on crates.io is an unrelated project.

To build a specific commit, use `cargo install --locked --git https://github.com/Arunjay4213/mosh-rs --tag v0.2.0 mosh`.
On Windows the installed `mosh-server.exe` only prints that the server is not supported there (see [Windows](#windows)).

[cargo-binstall](https://github.com/cargo-bins/cargo-binstall) installs the pre-built release binaries instead of compiling them:

```sh
cargo binstall mosh
```

It downloads the release archive for your platform from this repository's releases page and installs its programs into `~/.cargo/bin`.

### Android (Termux)

mosh-rs builds and runs inside [Termux](https://termux.dev) on Android.
Install Rust and ssh from Termux's packages, then build mosh-rs with cargo:

```sh
pkg install rust openssh
cargo install --locked mosh
```

Termux's `rust` package brings the toolchain cargo links with, and the build uses Termux's zlib instead of compiling one.
Put `~/.cargo/bin` first on `PATH`, before Termux's own `mosh` package (for example `export PATH=$HOME/.cargo/bin:$PATH` in `~/.bashrc`), then connect with `mosh user@host` as on Linux.
`mosh-server` also runs in Termux, but Android keeps no login records, so it never shows mosh's "detached Mosh session" warning.

### From source

Build on Linux or macOS with Rust 1.89 or later (the minimum, `rust-version` in `Cargo.toml`):

```sh
git clone https://github.com/Arunjay4213/mosh-rs
cd mosh-rs
cargo build --release
# binaries: target/release/mosh, target/release/mosh-client, target/release/mosh-server
```

To build the Windows client, see [Building for Windows](docs/ARCHITECTURE.md#building-for-windows).

## Usage

mosh-rs has the three programs of mosh with the same names and flags, and adds some flags of its own.
Existing scripts still work, apart from the differences listed in [Known limitations](#known-limitations).

```sh
mosh user@host                      # connect; type Ctrl-^ then . to quit
mosh host -- tmux attach            # run a command instead of a login shell
mosh --ssh="ssh -p 2222" host       # custom ssh command
mosh -p 60001 host                  # pin the server's UDP port (or a range: 60000:60010)
mosh --predict=always host          # local echo even on fast links
mosh --local 127.0.0.1              # run mosh-server locally, without ssh (takes an IP address, not a name)
mosh --scrollback host              # keep the session's output in your terminal's history (needs a mosh-rs server)
```

As in upstream, the escape key is Ctrl-^.
Ctrl-^ then `.` ends the session, Ctrl-^ then `d` leaves it running, and on Unix Ctrl-^ then Ctrl-Z suspends the client.
Most terminals produce Ctrl-^ when you press Ctrl+6 or Ctrl+Shift+6, and `MOSH_ESCAPE_KEY` changes it.

### Sessions

```sh
mosh host                 # start a session
mosh --ls host            # list your sessions on the host
mosh --attach host        # go on with the one you typed into last
mosh --attach host 2      # go on with number 2
mosh --kill host 2        # end number 2; asks first if a client is attached
```

A session stays when you close the window, shut the computer down, stop the client with plain `kill`, or type Ctrl-^ `d`.
It also stays when the computer crashes, runs out of battery or is lost.
It ends with its program, with Ctrl-^ `.`, with `--kill`, and when the server restarts.
`--attach` works from any computer that can log in to the host with ssh as the same user, and brings back the screen, colors, title and modes.
The client that had the session before is told and ends.

After Ctrl-^ `d`, mosh prints the command that comes back.
When you start a new session with a login shell, mosh says how many others are still running there without a client.
If you started a session with `--server`, give the same `--server` to `--ls`, `--attach` and `--kill`.

### Networks that block UDP

```sh
mosh host                   # UDP, and ssh if the server does not answer
mosh --relay=always host    # ssh from the start, never UDP
mosh --relay=never host     # UDP only, as in mosh 1.4
mosh --relay-server=~/.local/bin/mosh-server host   # if the sessions there run a stock server
```

The same encrypted packets travel through ssh to `mosh-server relay` on the host.
In the default mode, mosh keeps trying UDP and returns to it when it works again.
The window title starts with `[mosh over ssh]` meanwhile.
[Known limitations](#known-limitations) says when a key or an agent is needed.

### Installing the server on first connect

```sh
mosh user@host                    # on a host without mosh-server: asks first
mosh --install-server user@host   # says yes in advance
```

mosh installs the server of its own version as `~/.local/bin/mosh-server`, without root, and connects.
Your computer downloads it with `curl` or `wget` and sends it through a second ssh login, so the host needs no internet access.
An existing file is never replaced, so mosh does not update the server later; delete the file and connect again for that.
It works for Linux (x86_64, arm64, ARMv7, ARMv6) and macOS hosts.
If mosh's input is not a terminal, it asks nothing and prints the command to run.
With `--server`, `--ls`, `--attach` or `--kill`, mosh does not offer this.

A release build of `mosh` checks the server against a SHA-256 built into it.
A `mosh` built from source (cargo, AUR, COPR) checks the `.sha256` file next to the download, which finds a damaged file but not a replaced release.

### Notifications, keys and colors

A notification from a program on the server (OSC 9, 777 or 99, for example "build done") is passed to your terminal.
The newest eight that were sent while you were offline arrive when you are back.
`--notify=MODE` picks how (`auto`, `off`, `bell`, `osc9`, `osc777`, `osc99`), and `--notify-command=PROGRAM` runs a local program for each notification and bell.
Inside tmux, the notification itself needs `set -g allow-passthrough on`.
`mosh --ls` shows the last one that you have not answered with a key, below its session.

Programs that use the kitty keyboard protocol or xterm's modifyOtherKeys get keys such as Shift+Enter, if your terminal has them.
`--keyboard=off` stops mosh asking your terminal for these modes and its colors.

### Flags

These are the most used flags, and `mosh --help` lists every option:

| Flag | Meaning |
| --- | --- |
| `--server=COMMAND` | mosh-server command on the remote host (default: the first `mosh-server` on the `PATH` or in the [three folders](#linux-archives) mosh looks in) |
| `--ssh=COMMAND` | ssh command used to start the server (default `ssh`) |
| `-p`, `--port=PORT[:PORT2]` | server-side UDP port or range |
| `--predict=adaptive\|always\|never\|experimental` | local echo mode (`-a` is `always`, `-n` is `never`) |
| `--no-init` | do not send the terminal initialization string |
| `--local` | run mosh-server locally without ssh |
| `-4`, `-6` | IPv4 only, IPv6 only |
| `--scrollback` | keep the session's output in the local terminal's history; needs a mosh-rs server, falls back to upstream behavior with a notice otherwise (new in mosh-rs) |

On the server, `mosh-server new --scrollback MIB` caps how much undelivered history it holds (default 32 MiB, and `0` turns capture off).

### ssh ControlMaster

In the default mode the launcher learns the server's address through a fake `ProxyCommand`.
That needs a fresh ssh connection, so your open ControlMaster socket goes unused (upstream [mobile-shell/mosh#24](https://github.com/mobile-shell/mosh/issues/24)) and every session authenticates again.
With `--experimental-remote-ip=remote` the launcher asks the server for the address instead (`$SSH_CONNECTION`) and reuses a ControlMaster socket from `~/.ssh/config`, so later sessions open without logging in:

```
Host myhost
    ControlMaster auto
    ControlPersist 10m
    ControlPath ~/.ssh/cm-%C
```

```sh
mosh --experimental-remote-ip=remote myhost
```

One catch is that `remote` reports the address the server sees, which is wrong behind port-forwarding NAT.
`--experimental-remote-ip=local` resolves the name on your side and can also reuse the socket.
If a master socket is open and you use the default mode, mosh-rs prints a one-line hint naming the option.

### Environment variables

| Variable | Meaning |
| --- | --- |
| `MOSH_KEY` | session key passed from the launcher to `mosh-client`; removed from the environment once read |
| `MOSH_PREDICTION_DISPLAY` | default prediction mode (`adaptive`, `always`, `never`, `experimental`) |
| `MOSH_ESCAPE_KEY` | the client's escape key (default Ctrl-^) |
| `MOSH_RELAY` | default for `--relay` (`auto`, `always`, `never`; only in mosh-rs) |

## Compatibility

Each cell is the interop test ([PLAN.md](PLAN.md) section 3, oracle 4) run once per screen scenario.
A run is a scripted session over loopback through the `udp-impair` proxy, and its final screen is compared against a direct run of the same script.
The mosh 1.4 binaries are the Ubuntu 24.04 package.

| Client / server | Clean | 5% loss | 30% loss, 200 ms, reorder | 2 min blackout | Client roams |
| --- | :---: | :---: | :---: | :---: | :---: |
| mosh-rs client / mosh-rs server | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh-rs client / mosh 1.4 server | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh 1.4 client / mosh-rs server | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh 1.4 client / mosh 1.4 server (baseline) | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh-rs client with `--scrollback` / mosh-rs server | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh-rs client with `--scrollback` / mosh 1.4 server | ✅ | ✅ | ✅ | ✅ | ✅ |

✅ verified by the interop test (`INTEROP_FULL=1 tests/interop.sh`), with the screen scenarios seq, colors, vim, wide characters, resize and typing, on an 8-core arm64 Linux VM at commit 728e468, shortly before v0.1.0 (results in [STATUS.md](STATUS.md)).
These runs cover screen synchronization, not the features added in 0.2.0.
In the loss columns, loss starts once the session is up; session setup with 30% loss from the first packet is checked separately by `tests/interop-setup-loss.sh`.
Upstream's own test suite (`make check`, from the decd9b7 tree) also passes with a mosh-rs server, a mosh-rs client and both, with the same expected failures as upstream.

## Performance

### Against other remote shells

Version 0.2.0 was compared with ssh, mosh 1.4.0, tssh 0.1.29, Eternal Terminal 7.1.1, osewa 0.1.9 and koh 0.21.1 on an 8-core arm64 Linux VM, over simulated networks.
[docs/COMPARISON.md](docs/COMPARISON.md) has every table, including the cases where another tool is faster, and [tools/compare](tools/compare/README.md) repeats the measurement.
Times are medians in seconds.

| | mosh-rs 0.2.0 | mosh 1.4.0 | ssh | tssh (QUIC) | Eternal Terminal | osewa | koh |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Connect, no delay | 0.16 | 0.50 | 0.18 | 0.10 | 0.30 | 0.05 | 0.02 |
| Connect, 100 ms round trip | 1.36 | 1.81 | 1.38 | 2.30 | 2.01 | 0.45 | 0.23 |
| Server's answer to a key while a program prints 1 MB/s, 256 kbit/s link | 0.11 | 0.13 | over 30 | 4.6 | over 30 | 0.52 | 2.7 |
| The same, 300 ms round trip and 20% loss each way | 0.31 | 0.49 | over 30 | 10.3 | over 30 | 1.8 | 8.8 |
| Screen moves again after an address change, while typing | 0.21 | 0.28 | never | 3.8 | 13.9 | 0.23 | 0.47 |
| Screen moves again after a minute without a network | 0.93 | 1.71 | 20.1 | 0.74 | 1.6 | 0.37 | 4.3 |
| Connect where UDP is blocked, default settings | 2.2 | no | 1.4 | no | 2.0 | 0.80 | no |
| Same shell again after the client was killed | yes | no | no | yes | yes | yes | yes |

osewa and koh connect faster because their own server is always running; mosh-rs logs in with ssh and needs no daemon.
At 100 ms, 94% of typed letters were on the screen before the server could have answered; only mosh 1.4.0 and osewa also show letters early.

### Against mosh 1.4.0, earlier versions

The targets come from [PLAN.md](PLAN.md) section 5.
These numbers are from commit 7cab26f, shortly before v0.1.0.
`tools/bench` compared it with C++ mosh 1.4.0 (Ubuntu 24.04 package) on the same machine, an 8-core arm64 Linux VM (Neoverse-V1), with `target/release/bench --hour`.
[tools/bench/README.md](tools/bench/README.md) describes the workload.

| Metric | Target | mosh-rs | mosh 1.4.0 |
| --- | --- | --- | --- |
| Idle CPU over 60 s, client and server | 0.0% | 0.00%, 0.00% | 0.00%, 0.00% |
| Resident memory after a 1 hour session, client | no more than mosh 1.4.0 | 4.1 MiB | 14.3 MiB |
| Resident memory after a 1 hour session, server | no more than mosh 1.4.0 | 2.5 MiB | 9.9 MiB |
| Static binary size (aarch64 musl): mosh, mosh-client, mosh-server | under 4 MB | 0.8 MB, 1.2 MB, 1.1 MB | not measured (Perl script and dynamically linked binaries) |
| Client startup to its first terminal write | under 20 ms | 1.40 ms | 2.94 ms |
| Startup to the first frame, loopback | no slower than mosh 1.4.0 | 252.2 ms | 256.6 ms |
| Keystroke to screen with prediction, 300 ms RTT | one render, no visible delay | 0.09 ms, one render | 0.08 ms, one render |
| `seq 1 100000` until done on screen, loopback | no slower than mosh 1.4.0 | 110 ms | 130 ms |

Notes:

- The first frame takes about 250 ms in both because upstream's round-trip estimate starts at 1 second, which sets the first send interval to its 250 ms maximum; the measured commit keeps upstream's timing, which 0.2.0 changes ([PLAN.md](PLAN.md) section 13.5).
- Part of the memory difference is shared-library pages: the static mosh-rs binaries load no shared libraries.
- Where several runs were taken, the number is the median.

[docs/BENCHMARKS.md](docs/BENCHMARKS.md) compares v0.1.4 with mosh 1.4.0 over networks shaped by the kernel (tc netem: 50-300 ms round trips, jitter, 5% and 15% loss, 1 Mbit/s), with the method, every table and the raw data.
In short: keystroke latency, burst and blackout recovery times were the same; mosh-rs used less CPU (mosh-server 19-30% less on streaming output up to 100 ms RTT) and its launcher saved about 66 ms per connection.
It sent 4-5% more bytes when the screen scrolls continuously, and 3-4% more after its compressor was replaced by the C zlib shortly before v0.1.5.

## How it works

A mosh session has four layers, and mosh-rs ports each one from upstream.

1. Crypto: every UDP packet is AES-128 in OCB3 mode with a 16-byte tag, keyed by a secret the server prints once over ssh.
2. Transport (SSP): each side keeps numbered snapshots of a state object and sends only the diff from the snapshot the other side last acknowledged.
   A lost packet is never resent; a newer diff replaces it.
   The server also switches to a new client address on the first valid packet from it, which is how roaming works.
   When UDP is blocked, mosh-rs carries the same encrypted packets through ssh.
3. State objects: the client sends keystrokes and resizes, and the server sends its terminal screen, encoded as the escape sequences that redraw the client's copy.
4. Frontend: `mosh` starts `mosh-server` over ssh, `mosh-server` runs your shell in a pseudoterminal, and `mosh-client` draws the mirrored screen plus predicted local echo.

```text
 local machine                                                 remote host
+--------------+     UDP: AES-128-OCB3 + SSP diffs     +--------------+     +-----+     +-------+
| mosh-client  | <-----------------------------------> | mosh-server  | <-> | pty | <-> | shell |
| (prediction) |   keystrokes ->     <- screen diffs   | (emulator)   |     +-----+     +-------+
+--------------+                                       +--------------+
       ^                                                      ^
       +------- mosh launcher: ssh host -- mosh-server new ---+  (to start the session and exchange the key)
```

The full design is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Scrollback

Upstream mosh has no scrollback because the client switches the local terminal to the alternate screen and the server throws away rows that scroll off.
With `mosh --scrollback` and a mosh-rs server, the server records every row that leaves the top of the screen, plus the rows on screen when a program clears it.
It sends them in a new protobuf field that upstream peers ignore, and the client writes them into your terminal's normal history, so the mouse wheel and your terminal's search work as they do over ssh.
Full-screen programs like vim and less run in your terminal's own alternate screen.
Nothing they draw enters history, and the screen from before them comes back when they exit.

The screen is always current, but on a large burst history can lag behind.
5000 lines arrive in about 1.5 seconds on a fast network, and in about 4 seconds at 100 ms round trip with 5% loss ([comparison](docs/COMPARISON.md)).
The server limits how much history is on the way, so that it survives packet loss and does not hold up your typing.
The remote program is never paused to wait for history.
If more than 32 MiB of history is waiting (say your laptop sleeps during a long build), the oldest undelivered lines are dropped and a dim line in your history says how many.
There is one known limit: changing the window height can lose or repeat a few rows, because terminals keep the bottom of the screen on resize while mosh's emulator keeps the top.
If you come back to such a session with `--attach --scrollback`, up to 1 MiB of its earlier history is sent again.
Against an upstream server, `--scrollback` falls back to normal mosh behavior and shows the notice "mosh: Server does not support scrollback; using the alternate screen."

`ssh host mosh-server --version` prints `mosh-server (mosh-rs ...)` if the server is from mosh-rs.
If another one comes first there, name the mosh-rs one: `mosh --scrollback --server=/path/to/mosh-server host`.

## Windows

The Windows client puts the console into VT mode.
Keys then arrive as the same bytes a Unix terminal sends, so there is no key translation layer.
It starts the server with the `ssh.exe` that ships with Windows 10 and later, and assumes `TERM=xterm-256color` when TERM is unset, which it normally is on Windows.
`mosh.exe` and `mosh-client.exe` link the C runtime statically and import only DLLs that ship with Windows, so they run on a clean install without the Visual C++ redistributable.

The client was tested by hand with 0.1 versions in Windows Terminal on an ARM64 Windows 11 laptop (the x86_64 build under emulation) against a Linux server ([INTERVENTIONS.md](INTERVENTIONS.md)).
With 0.2, closing the Windows Terminal window, coming back with `--attach`, `--ls` and `--kill` were tried by hand there with the native ARM64 build.
Connecting, typing, `ls --color`, vim, UTF-8 output, Ctrl-C, resizing and quitting all worked.
The session stayed live when Wi-Fi was turned off and back on.
Sleep and wake was tested on 2026-10-13 with `top` running, and after a minute asleep the session was live and `top` kept updating.
While `top` redrew, `mosh-client.exe` used 0.1% of one core and 14.7 MB of memory, measured over 60 seconds.

## How correctness is checked

The checks compare mosh-rs with upstream's own C++ code.
The commands are in `tests/` and the results in [STATUS.md](STATUS.md).

- Reference oracles: small C++ harnesses linked against the upstream build dump the emulator's screen, `new_frame` output, and encrypted packets, and the Rust versions must produce byte-identical output.
- Crypto: every packet is encrypted with AES-128-OCB3 from the RustCrypto [`aes`](https://crates.io/crates/aes) and [`ocb3`](https://crates.io/crates/ocb3) crates, and the key schedule is wiped on drop as in upstream.
  `tests/tests/crypto_conformance.rs` encrypts and decrypts random packets with both implementations; the output is byte-identical, both reject tampered packets and malformed keys, and the RFC 7253 test vectors pass.
- Differential fuzzing runs generated escape-sequence inputs and random screen pairs through both emulators, and any mismatch is minimized and fixed.
- Recorded sessions (bash, vim, less, htop, tmux, the Claude Code TUI, `seq`, a resize, 256-color and truecolor, wide characters and emoji) and inputs from upstream's own emulation tests are replayed through both emulators.
- The interop matrix and upstream's `make check` run with mosh-rs and C++ programs in every combination (see [Compatibility](#compatibility)).
- End-to-end tests drive the real binaries, mostly in tmux, and most cases also run the C++ program for comparison.
  They cover the client, the server, prediction timing at 300 ms round trip, the launcher's options and messages compared with `/usr/bin/mosh`, terminfo answers for every terminal type, and a hostile scrollback server.
- The scrollback oracle requires `seq 1 50000` run through mosh-rs inside tmux to appear in history exactly, with no gaps, duplicates, or blank lines.
  That includes runs under 30% loss, around vim, less and `clear`, across a width resize, and against an upstream server (height resizes have the known limit in [Scrollback](#scrollback)).

The main recorded results, from v0.1.2: the interop matrix passed, differential fuzzing found no mismatches, recorded sessions were cell-exact at two sizes, terminfo answers were identical, and `make check` failed only where upstream expects it.

The terminal, network, and mosh crates use `#![forbid(unsafe_code)]`.
`unsafe` appears only in the platform crate, and each block has a stated invariant.
In a test with a v0.1 version, a hostile server that sends a 1,000,000-line-feed history line was rejected while the client peaked at 6.2 MB of memory.

The transport is a line-by-line port of upstream's, apart from the differences that [PLAN.md](PLAN.md) sections 9 and 13 list.

## How this was built

AI coding agents wrote the port, working from the upstream mosh source under a written plan, [PLAN.md](PLAN.md).
Every module that has an upstream counterpart was [checked against it](#how-correctness-is-checked) and reviewed line by line.
The record of the work is in this repository:

- [PLAN.md](PLAN.md): the plan the port follows, including the allowed differences from upstream.
- [STATUS.md](STATUS.md): the status log, with the commands run and their measured results.
- [INTERVENTIONS.md](INTERVENTIONS.md): every time the work needed outside help or departed from the plan.
- [reviews/](reviews/): the code reviews and how each finding was resolved.

## Project layout

| Path | What it holds | Ported from |
| --- | --- | --- |
| `crates/terminal` | VT parser, framebuffer, `Display` and `new_frame`; pure Rust, no I/O | `src/terminal` |
| `crates/network` | OCB3 crypto, protobuf messages, SSP transport | `src/crypto`, `src/network`, `src/protobufs` |
| `crates/platform` | local tty, pseudoterminal, process spawning, UDP sockets, the select loop; the only platform-specific crate | `src/util`, `src/frontend`, `src/network` (sockets) |
| `crates/mosh` | state sync, client, prediction overlay, server, launcher; builds `mosh`, `mosh-client`, `mosh-server` | `src/statesync`, `src/frontend`, `scripts/mosh.pl` |
| `ref/` | C++ oracle harnesses linked against the upstream build (not shipped) | |
| `tools/` | `udp-impair`, corpus recorder, bench (not shipped) | |
| `tests/` | end-to-end and conformance tests; `tests/run-all.sh` runs them all | |
| `scripts/` | upstream build for the oracles, static release build, CI helpers | |

## Contributing

Contributions are welcome.
The one firm rule is that behavior must match upstream mosh master (decd9b7) exactly, apart from the deviations in [PLAN.md](PLAN.md) section 9 and the additions in section 13.
Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request, and the [Code of Conduct](CODE_OF_CONDUCT.md) before joining a discussion.

## Security

Please report vulnerabilities privately, as [SECURITY.md](SECURITY.md) describes, not in public issues.

## License and attribution

mosh-rs is a port of mosh, which is GPLv3, so it is licensed under the [GNU General Public License v3.0 or later](LICENSE).

mosh was created by **Keith Winstein** and the mosh authors.
The protocol, the emulator design, the prediction overlay, and the test suite that mosh-rs is checked against are their work.
See [mosh.org](https://mosh.org), the upstream repository [mobile-shell/mosh](https://github.com/mobile-shell/mosh), and the paper ["Mosh: An Interactive Remote Shell for Mobile Clients"](https://mosh.org/mosh-paper.pdf) (Winstein and Balakrishnan, USENIX ATC 2012).

Please report mosh-rs bugs here, not upstream.
