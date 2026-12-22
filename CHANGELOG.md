# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-22

### Added

- Attach to a running session: `mosh --ls host` lists your sessions on a host, `mosh --attach host` goes on with the one you typed into last (`mosh --attach host 2` with number 2) from any computer, and `mosh --kill host 2` ends one. The screen, colors, title and modes come back as they were. It works after your computer crashed, ran out of battery or was lost, needs no tmux or screen, and the client that had the session before is told and ends. Needs a mosh-rs 0.2 server; a mosh 1.4.0 client can attach with `mosh --server='mosh-server attach 2' host` (PLAN.md 13.1).
- `Ctrl-^ d` detaches: mosh ends here, the session goes on, and the command that comes back to it is printed. A new session with a login shell first says how many others are still running on the host without a client.
- Networks that block UDP: when the server does not answer over UDP, the session goes on over ssh by itself, and returns to UDP when that works again. No port has to be opened. If UDP is blocked from the start, the first ssh connection is used, so there is no second password; a connection that is needed later, and on Windows every one, needs a key or an agent. The window title says `[mosh over ssh]` meanwhile. `--relay=never` turns it off, `--relay=always` uses ssh from the start, and `MOSH_RELAY` sets the default. Needs mosh-rs 0.2 on your computer and the `mosh-server` of mosh-rs 0.2 on the host to carry the packets; the session itself can run on an older or a mosh 1.4.0 server, if `--relay-server` names the mosh-rs 0.2 one (PLAN.md 13.2).
- Notifications: a desktop notification that a program on the server sends (OSC 9, OSC 777 or OSC 99, for example "build done") now reaches your terminal; the newest eight that were sent while you were offline arrive when you are back. `--notify=MODE` picks how it is shown, `--notify=off` turns it off, and `--notify-command=PROGRAM` runs a local program for each notification and bell. `mosh --ls` shows what still waits for you, below its session. Needs mosh-rs 0.2 on both ends (PLAN.md 13.3).
- Shift+Enter, Ctrl+Enter and other keys that plain terminals cannot tell apart now reach programs that ask for them (the kitty keyboard protocol and xterm's modifyOtherKeys), if your terminal has them. `--keyboard=off` turns this off. Needs mosh-rs 0.2 on both ends.
- Dim and struck-through text, and double, curly, dotted, dashed and colored underlines. Programs that ask for the terminal's foreground and background color get an answer, so they can choose a light or dark theme. Needs mosh-rs 0.2 on both ends.
- Connecting to a host that has no `mosh-server`: mosh offers to install its own version for your user (`~/.local/bin/mosh-server`, no root needed), checks the download and connects. It asks first; `--install-server` says yes in advance. Linux (x86_64, arm64, ARMv7, ARMv6) and macOS hosts (PLAN.md 13.4).

### Changed

- Closing the window, shutting the computer down or `kill` no longer ends the session when the server is mosh-rs of this version or later: the session goes on, and `mosh --attach` comes back to it. `Ctrl-^ .` still ends it. With a mosh 1.4.0 client or server nothing changes.
- `mosh` finds `mosh-server` on the host in `~/.local/bin`, `/usr/local/bin` and `/opt/homebrew/bin` when it is not on ssh's PATH, so `--server` is not needed for these. `--server=mosh-server` sends the command that mosh 1.4.0 sends, for a key that is restricted to it in `authorized_keys`.
- `mosh` keeps its first ssh connection open for up to 15 seconds after the session has started, in case the session needs it. `--relay=never` stops that.
- `mosh-client` asks your terminal for its colors and keyboard modes when it starts, and waits at most a quarter of a second for the answer. `--keyboard=off` stops that.
- `--l` (for `--local`), `--i` and `--in` (for `--init`) are no longer accepted as abbreviations, because new options begin with the same letters.
- The answer to a key is sent at once instead of waiting for the next send interval.
- The first screens after connecting do not wait for a measured round trip.
- After it has lost contact, the client asks for the server more often: every 500 ms at first, and every 3 seconds, as before, after three minutes.
- With `--scrollback`, the server sends more history at a time when the link can carry it, and less while you type.
- The server no longer sends half-drawn screens while a program is still writing.
- The message about lost contact names the server.

### Fixed

- Terminals with more than 256 colors get `TERM=xterm-256color` on the server instead of `xterm`.
- `mosh` accepts only an IP address as the server's address from the host.
- A signal that reaches `mosh-client` while it starts is no longer lost.

## [0.1.6] - 2026-12-21

### Added

- Cursor shapes: a program's cursor shape (block, underline or bar, blinking or steady; DECSCUSR) now shows in your terminal, for example the bar in vim's or neovim's insert mode. The terminal's own cursor comes back when mosh exits or is suspended. Needs mosh-rs 0.1.6 on both ends (PLAN.md 9.21).
- Clipboard: copying inside tmux on the server now reaches your local clipboard (tmux sends OSC 52 without naming a selection, which mosh 1.4.0 ignores). A mosh-rs 0.1.6 server is enough for this; the client can be mosh 1.4.0. With mosh-rs 0.1.6 on both ends, also: copies of up to about 24 KB of text (mosh 1.4.0: about 12 KB), the primary selection kept apart from the clipboard, and copying the same text again after you copied something else locally. A copy over the limit is dropped instead of arriving cut off (PLAN.md 9.22).
- Release builds for 32-bit ARMv6 Linux (`arm-unknown-linux-musleabihf`: Raspberry Pi 1, Zero and Zero W): a static archive, and the `armhf` .deb is now built from it, so the one armhf package runs on every Raspberry Pi with 32-bit Raspberry Pi OS (which calls its ARMv6 userland armhf) as well as on Debian and Ubuntu armhf; the armhf .deb of v0.1.5 held ARMv7 binaries and stopped with "Illegal instruction" on ARMv6 boards. The armv7 archive stays, because on a 64-bit ARM kernel the ARMv6 build's CP15 barriers are emulated, which made bulk output about 30% slower in a measurement (none on a 32-bit kernel). The Release workflow runs the ARMv6 binaries under `qemu-arm -cpu arm1176` (the Pi Zero CPU), including a loopback session, and tests the .deb in a Raspberry Pi OS (Raspbian 12) container too. The README `uname -m` case picks the ARMv6 archive for `armv6l`.
- `scripts/install.sh`, an install script for Linux and macOS: `curl -fsSL https://raw.githubusercontent.com/Arunjay4213/mosh-rs/main/scripts/install.sh | sh`. It picks the archive from the OS and CPU (x86_64, arm64, ARMv7, ARMv6 when the release has it), downloads the latest release or `--version`, checks the SHA-256 and stops before installing anything if a step fails, and installs the three programs, the man pages and the bash completion into `/usr/local` (with sudo when needed) or `~/.local`. `--uninstall` removes them. It is POSIX sh (dash and busybox), needs only curl or wget, and was tested in Ubuntu 24.04 (arm64, amd64), Debian 12 (arm64, armv7), Fedora and Alpine containers as root and as a user without sudo; the macOS path is untested. README: the one-liner in Quick start and an "Install script" section.
- The Release workflow writes the GitHub release body: an intro and install table (`packaging/release-notes-head.md`) and the CHANGELOG.md section for the tag's version (`scripts/release-notes.sh`). A tag whose version has no CHANGELOG section fails the release before anything is built or published. A manual run keeps the notes as the `release-notes` workflow artifact.

### Changed

- Dependencies: nix 0.32.0, rand 0.10.5, zeroize 1.9.2, and windows-sys 0.101.0.
- README: `winget install Arunjay4213.mosh-rs` works.

## [0.1.5] - 2026-12-08

### Added

- Packaging: `.deb` and `.rpm` packages for x86_64 and arm64 Linux, built from the static release binaries with nfpm (`packaging/nfpm.yaml`). The package is named `mosh-rs` and conflicts with the distribution's `mosh` package (both install `/usr/bin/mosh`), so apt asks before removing `mosh` and `dpkg -i` and dnf refuse; there is no Replaces or Obsoletes. Every release run installs them in clean Ubuntu 24.04, Debian 12 and Fedora containers, runs a real `mosh --scrollback` session between two containers, removes them, and checks the conflict (`scripts/test-linux-packages.sh`).
- Man pages `mosh(1)`, `mosh-client(1)` and `mosh-server(1)`, adapted from upstream's with the `--scrollback` options and this project's bug address, and upstream's bash completion with `--scrollback` added; installed by the packages and the Homebrew formula, and shipped in `man/` and `bash-completion/` in the Linux and macOS archives.
- Release builds for Intel Macs (`x86_64-apple-darwin`) and Windows on Arm (`aarch64-pc-windows-msvc`, static C runtime like the x86_64 build).
- Release builds for 32-bit ARM Linux (`armv7-unknown-linux-musleabihf`, for example 32-bit Raspberry Pi OS on a Pi 2 or newer): a static archive and an `armhf` .deb (no .rpm, as Fedora dropped 32-bit ARM), tested by the Release workflow under qemu in Ubuntu 24.04 and Debian 12 containers, including a real session between two of them. The armv7 `mosh-server` reads glibc's 32-bit ARM utmp records, so it warns about detached sessions as upstream does (PLAN.md 9.15).
- `cargo binstall mosh` installs the pre-built release binaries (`[package.metadata.binstall]`). The `mosh-server` binary now requires the default-on `server` feature, so binstall accepts the Windows zip, which has no server.
- The Release workflow updates the Homebrew tap and Scoop bucket after a tagged release (Intel Macs and Windows ARM64 included), when the `PACKAGE_REPOS_TOKEN` secret is set.
- README: the archive install commands stop at the first failed step (`curl -f`, `&&`, PowerShell `$ErrorActionPreference = "Stop"` and a checksum `throw`), say which CPUs have builds, explain `--server=~/.local/bin/mosh-server` for a server installed without sudo, and note that `cargo install` needs a C linker.
- README: install sections for `.deb`, `.rpm`, the AUR package maintained by Velocifyer, `cargo binstall`, Intel Macs and Windows on Arm. `docs/PACKAGING.md` documents the packaging and the plan for an apt repository and a Fedora COPR (`packaging/copr/mosh-rs.spec`).
- `mosh-server` writes utmp and wtmp login records as upstream's Debian and Ubuntu build does: `who` shows `mosh [PID]` while no client is attached and `<ip> via mosh [PID]` while one is, and the next login warns "Mosh: You have a detached Mosh session on this server" about a session whose client went away. The records are written through libutempter's helper program (`libutempter0` on Debian and Ubuntu), because the static release binary cannot load the library; without the helper nothing is written, as with an upstream server built without utempter (PLAN.md 9.2). `man/mosh-server.1` says so, and the .deb and .rpm packages recommend libutempter.

### Fixed

- Android: mosh-rs builds and runs in Termux (`cargo install --locked mosh` inside Termux). It did not compile for Android before (no `nl_langinfo` and `getutxent` in bionic at API 24, and `getnameinfo`'s `size_t` length). Android has no `/bin/sh`, so the launcher's `SHELL` for ssh's ProxyCommand and the server's fallback shell use `$PREFIX/bin/sh` there, else `/system/bin/sh`, which Termux patches into upstream at build time (PLAN.md 9.20). CI checks the four Android targets with clippy.
- NixOS: `mosh-server` also finds libutempter's helper at `/run/wrappers/bin/utempter`, where the `programs.mosh` module installs it, so it writes login records there as upstream does (PLAN.md 9.2).
- Compression now uses the C zlib (built from the source bundled with libz-sys and linked statically, on every target except Android, where libz-sys links the system zlib) instead of the pure-Rust zlib-rs, so every compressed frame is byte-identical to upstream's. zlib-rs at the default level runs zlib-ng's `deflate_medium` algorithm, which made the frames of continuously scrolling output 2.7 bytes larger on average (about 2% of those frames, about 1.3% of the server's bytes on the wire). Building from source now needs a C compiler (the same toolchain Rust already needs as a linker on Linux, macOS and Windows). The release binaries get 4-72 KB smaller.
- `mosh --scrollback`: when the client's first datagrams were lost and a paste or fast typing followed at once, the server's first frame could predate the scrollback capability, and the client then stayed in the alternate screen for the whole session as if the server were an old one. A later announcement now switches it to scrollback mode (`tests/scrollback.sh startloss`).
- Static Linux builds: with `LANG=C` the "needs a UTF-8 native locale" message names the charset `US-ASCII` as upstream does (musl calls it `ASCII`). With no locale variables set at all, the static builds run, because musl's default locale is UTF-8, where upstream refuses (PLAN.md 9.19).
- README: a Quick start near the top; the project is described as a young v0.1 project with no independent security audit instead of "pre-alpha"; `mosh --local` takes an IP address (`mosh --local 127.0.0.1`); Known limitations lists `--bind-server=IP` (not supported), the mosh-rs version strings, the utempter helper requirement and the unknown-`TERM` fallback.

## [0.1.4] - 2026-11-05

### Fixed

- Windows: `mosh.exe` and `mosh-client.exe` did not start on a clean Windows install (exit code 0xC0000135, STATUS_DLL_NOT_FOUND) because the MSVC build linked the Visual C++ runtime dynamically and needed `VCRUNTIME140.dll` from the redistributable. The release build now links the C runtime statically (`+crt-static`), so the executables depend only on DLLs that ship with Windows. Found by winget's validation of the 0.1.3 manifest.

## [0.1.3] - 2026-10-14

### Added

- Launcher: when the default address discovery is about to bypass an open ssh ControlMaster socket (it runs ssh with `-S none`, as mosh.pl does; upstream issue #24), `mosh` prints one hint naming `--experimental-remote-ip=remote`, which reuses the socket so later sessions open without logging in again (PLAN.md 9.18). The README has a new "ssh ControlMaster" section with the configuration and the measured behaviour of both modes.
- Packaging: a Homebrew tap (`brew install Arunjay4213/mosh-rs/mosh-rs`, macOS on Apple silicon and Linux) and a Scoop bucket (`scoop bucket add mosh-rs https://github.com/Arunjay4213/scoop-mosh-rs`); a winget manifest is submitted.

### Fixed

- README: the Windows install block downloaded the v0.1.1 zip under a v0.1.2 folder name; the crates.io install is `cargo install --locked mosh`.

## [0.1.2] - 2026-10-13

### Fixed

- Tests: the end-to-end suites no longer fail intermittently on loaded CI runners. The remote command of the command-output tests waits until the client is connected before printing, the resize probes wait for the new pty size, every wait has a deadline of at least three times its idle time, the timing tests in `prediction_e2e` and `udp_impair` run one at a time, and no cargo test binds in `scrollback.sh`'s port range (INTERVENTIONS.md, CI flakiness).
- `mosh --help` now points bug reports at <https://github.com/Arunjay4213/mosh-rs/issues> instead of the upstream mailing list (#42, PLAN.md 9.17).
- `mosh` run from an extracted release folder on Linux and macOS finds the `mosh-client` next to it, as the Windows build already did; before it failed with `Can't exec "mosh-client"` and `Can't count colors` unless the folder was on PATH (PLAN.md 9.16).
- Launcher error messages no longer carry Perl's `at ./mosh line N.` suffix copied from mosh.pl (PLAN.md 9.17).
- Launcher: the exit code after a failed host lookup is the resolver's errno as in mosh.pl, no longer a stale value left by an earlier library call (`mosh --experimental-remote-ip=local -6 127.0.0.1` exited 14 instead of 255).
- Internal: `cargo build --workspace` compiles on macOS again (`tools/bench` passed `TIOCSCTTY` with the wrong integer type for Darwin).
- Tests: `prediction_e2e`, `client_e2e` and `tests/scrollback.sh` find leftover servers with `lsof` where `ss` is missing (macOS), `scrollback.sh` uses a `mkdir` lock where `flock` is missing, and the `ref/` oracle Makefiles take the compiler and the OpenSSL and terminfo link flags from upstream's configured build so they link with clang++ on macOS.

## [0.1.1] - 2026-10-13

### Added

- crates.io packaging: `cargo install mosh` builds and installs `mosh`, `mosh-client`, and `mosh-server` from source (Rust 1.89 or later). The four crates (`mosh-terminal`, `mosh-platform`, `mosh-network`, `mosh`) carry crates.io metadata, and a publish workflow uploads them in dependency order after a successful tagged release.

### Fixed

- macOS: `mosh` could not connect to any host ("Could not connect to HOST, last tried :", then "Did not find remote IP address"), because it read the address family at the Linux position of a socket address. It now connects; verified with a real session from an Apple silicon Mac to a Linux server.
- Windows: if the console input could not be set up, `mosh-client` crashed with a Rust panic; it now prints the error and exits 1 (P1).
- Windows: Ctrl+Break no longer leaves the console without echo and line editing; it shuts the session down cleanly and restores the console, and `mosh.exe` waits for the client to finish (P2).
- Internal: a lint exception without a stated reason was removed (P3).
- Linux `mosh-server`: reading the login records for the "detached session" warning now ignores a file that is not in the expected format instead of misreading it; the direct read is documented as a deliberate difference from upstream (P4).
- Windows: a failure to read the console's code page is reported at startup instead of leaving the wrong code page after exit (P5).
- Windows: escape sequences render even if a parent program turned off processed output (P6).
- Windows: an internal wait with nothing to watch no longer spins the CPU (P7).
- Windows: a console read error is reported as `read: <message>` instead of ending the session silently (P8).
- Error messages now read like upstream's (`setlocale: No such file or directory`, without Rust's "(os error 2)") on every platform (P9).
- Internal: the two address decoders agree on IPv6 flow labels and scope ids; now one shared decoder (P10).
- Cygwin: the terminal is put in UTF-8 input mode as on Linux and macOS (P11).
- Internal: undocumented public items in the platform crate are now a build error (P12).
- Windows: IPv6 link-local addresses with a zone (`fe80::1%3`) are accepted, as on unix (P13).

## [0.1.0] - 2026-10-13

### Added

- Cargo workspace with the `terminal`, `network`, `platform`, and `mosh` crates, the release profile, and the Windows cross-compile target.
- `mosh-terminal`: the terminal emulator and `Display::new_frame`, ported from mosh master (decd9b7), cell-exact against upstream on the session corpus and differential fuzzing; a TERM capability table generated from the terminfo database (PLAN.md 9.6).
- `mosh-network`: AES-128-OCB3 crypto, protobuf messages, and the SSP transport, byte-exact against upstream; malformed input from a keyed peer is dropped instead of aborting (PLAN.md 9.8).
- `mosh-server`, `mosh-client` with the prediction overlay, and the `mosh` launcher (mosh.pl's options and `--fake-proxy` address discovery), interoperating with mosh 1.4.0 in every client/server pair.
- Scrollback (`mosh --scrollback`, `mosh-server new --scrollback MIB`): history of the session in the local terminal's own scrollback, with full-screen programs forwarded to the local terminal's alternate screen; old peers are unaffected.
- Windows client: `mosh.exe` and `mosh-client.exe` for Windows Terminal, cross-compiled from Linux, defaulting TERM to `xterm-256color` (PLAN.md 9.12).
- Static musl Linux build (`scripts/build-release.sh`) and a release workflow for Linux x86_64 and arm64, macOS arm64 and Windows x86_64.
- Test suite: reference oracles in `ref/`, differential fuzzing (`vt-fuzz`), the interop matrix, upstream's `make check` with mosh-rs binaries, the scrollback oracle, and `tools/bench`.

[Unreleased]: https://github.com/Arunjay4213/mosh-rs/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.2.0
[0.1.6]: https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.1.6
[0.1.5]: https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.1.5
[0.1.4]: https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.1.4
[0.1.3]: https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.1.3
[0.1.2]: https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.1.2
[0.1.1]: https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.1.1
[0.1.0]: https://github.com/Arunjay4213/mosh-rs/releases/tag/v0.1.0
