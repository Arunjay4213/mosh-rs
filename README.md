<div align="center">

<h1>
<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo/logo-dark.svg">
<img src="docs/assets/logo/logo-light.svg" alt="mosh-rs" width="420">
</picture>
</h1>

<p><strong>A remote shell that survives bad networks, sleep and closed windows.<br>mosh, rewritten in Rust.</strong></p>

[![CI](https://github.com/Arunjay4213/mosh-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/Arunjay4213/mosh-rs/actions/workflows/ci.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)
[![MSRV 1.89](https://img.shields.io/badge/MSRV-1.89-orange.svg)](https://blog.rust-lang.org/)
[![GitHub release](https://img.shields.io/github/v/release/Arunjay4213/mosh-rs?include_prereleases)](https://github.com/Arunjay4213/mosh-rs/releases)

<img src="docs/assets/demo.gif" alt="A real mosh-rs session recorded in tmux: the Rust client connects to the Rust server through a UDP proxy, runs uname -a and ls --color, prints seq 1 300 and scrolls back through it in the local terminal history, keeps the session through a 12-second network blackout while the blue &quot;Last contact N seconds ago&quot; bar counts up, catches up, and quits with Ctrl-^ ." width="720">

[Install](#install) · [Usage](docs/USAGE.md) · [Comparison](#compared-with-other-tools) · [Limitations](#limitations) · [Contributing](CONTRIBUTING.md)

</div>

mosh-rs keeps your remote session alive when you change networks, close your laptop or lose the connection.
Letters appear as you type them, even on a slow link.
It works with the mosh 1.4 clients and servers you already have.

With mosh-rs on both ends you also get:

- **Sessions you can come back to.** Close the window or lose the computer, then run `mosh --attach host` from anywhere. No tmux needed.
- **A way through firewalls.** If the network blocks UDP, the session runs over ssh by itself.
- **Real scrollback** in your terminal's own history, with `mosh --scrollback`.
- **A native Windows client**, no WSL needed.
- **Server setup on first connect.** If a host has no `mosh-server`, mosh offers to install it, without root.
- **Notifications, clipboard, Shift+Enter and cursor shapes** passed on to your terminal.

## Install

| Platform | Command |
| --- | --- |
| macOS, Linux (Homebrew) | `brew install Arunjay4213/mosh-rs/mosh-rs` |
| Linux, macOS (script) | `curl -fsSL https://raw.githubusercontent.com/Arunjay4213/mosh-rs/main/scripts/install.sh \| sh` |
| Windows | `winget install Arunjay4213.mosh-rs` |
| Fedora | `sudo dnf copr enable arunjay4213/mosh-rs && sudo dnf install mosh-rs` |
| Arch Linux | `yay -S mosh-rs` |
| Rust | `cargo install --locked mosh` |

[docs/INSTALL.md](docs/INSTALL.md) covers `.deb` and `.rpm` files, Scoop, Termux, signatures and building from source.

## Use

```sh
mosh user@host            # connect
mosh --ls host            # list your sessions there
mosh --attach host        # come back to the last one
mosh --kill host 2        # end session 2
mosh --scrollback host    # keep output in your terminal's history
```

Press Ctrl-^ (Ctrl+6 on most keyboards), then `d` to leave the session running or `.` to end it.
[docs/USAGE.md](docs/USAGE.md) has the rest.

## Compared with other tools

Median times in seconds, measured with 0.2.0 over simulated networks:

| | mosh-rs | mosh 1.4 | ssh | Eternal Terminal | osewa |
| --- | --- | --- | --- | --- | --- |
| Connect, 100 ms round trip | 1.36 | 1.81 | 1.38 | 2.01 | **0.45** |
| Key response during heavy output, 256 kbit/s | **0.11** | 0.13 | over 30 | over 30 | 0.52 |
| Same, 300 ms round trip and 20% loss each way | **0.31** | 0.49 | over 30 | over 30 | 1.8 |
| Recover after changing networks while typing | **0.21** | 0.28 | never | 13.9 | 0.23 |
| Recover after a minute offline | 0.93 | 1.71 | 20.1 | 1.6 | **0.37** |
| Connect when UDP is blocked | 2.2 | no | 1.4 | 2.0 | **0.80** |
| Come back after the client is killed | yes | no | no | yes | yes |

osewa connects faster because its own server is always running; mosh-rs needs only ssh.
[docs/COMPARISON.md](docs/COMPARISON.md) has every result, also for tssh and koh.

## Limitations

- mosh-rs is young and has had no independent security audit.
- The server runs on Linux and macOS, not on Windows.
- There is no port forwarding, X forwarding or ssh agent forwarding.

[Full list](docs/USAGE.md#known-limitations).

## How it was built

AI coding agents wrote mosh-rs from the original mosh source, following a [written plan](PLAN.md).
Its output is [tested against the original C++ code](docs/TESTING.md), and the [reviews](reviews/) and [status log](STATUS.md) are public.
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) explains the design.

Found a bug? [Open an issue](https://github.com/Arunjay4213/mosh-rs/issues), or report a vulnerability [privately](SECURITY.md).

## License

[GPL-3.0 or later](LICENSE), like mosh.
mosh was created by Keith Winstein and the mosh authors, and the protocol and design are their work: see [mosh.org](https://mosh.org).
mosh-rs is an independent project, not affiliated with them.
