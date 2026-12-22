mosh-rs is a Rust port of mosh, wire-compatible with mosh 1.4, with a native Windows client. With mosh-rs on the server too, sessions stay when you close the window (`mosh --attach` comes back), run over ssh where UDP is blocked, and can keep scrollback (`mosh --scrollback`).

## Install

| Platform | Command or file |
| --- | --- |
| macOS (Apple silicon and Intel), Linux with Homebrew | `brew install Arunjay4213/mosh-rs/mosh-rs` |
| Linux, macOS without Homebrew | `curl -fsSL https://raw.githubusercontent.com/Arunjay4213/mosh-rs/main/scripts/install.sh \| sh` ([read the script](https://github.com/Arunjay4213/mosh-rs/blob/main/scripts/install.sh)) |
| Debian, Ubuntu (amd64, arm64, armhf) | `sudo apt install ./mosh-rs_@VERSION@-1_<arch>.deb` |
| Fedora, RHEL (x86_64, aarch64) | `sudo dnf install https://github.com/Arunjay4213/mosh-rs/releases/download/v@VERSION@/mosh-rs-@VERSION@-1.x86_64.rpm` |
| Windows (x64, ARM64) | `winget install Arunjay4213.mosh-rs` (may lag a few days), or `scoop bucket add mosh-rs https://github.com/Arunjay4213/scoop-mosh-rs` then `scoop install mosh-rs`, or the zip below |
| Any Linux (static) | the `*-unknown-linux-musl*.tar.gz` archive for your CPU |
| With Rust | `cargo binstall mosh` (prebuilt) or `cargo install --locked mosh` |
| Arch Linux | `yay -S mosh-rs` (community AUR package) |
| Android (Termux) | `pkg install rust openssh` then `cargo install --locked mosh` |

Each file has a `.sha256` next to it. Full instructions: [docs/INSTALL.md](https://github.com/Arunjay4213/mosh-rs/blob/main/docs/INSTALL.md).

## Changes

