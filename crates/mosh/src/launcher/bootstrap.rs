// Mosh: the mobile shell
// Copyright 2012 Keith Winstein
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <http://www.gnu.org/licenses/>.
//
// In addition, as a special exception, the copyright holders give
// permission to link the code of portions of this program with the
// OpenSSL library under certain conditions as described in each
// individual source file, and distribute linked combinations including
// the two.
//
// You must obey the GNU General Public License in all respects for all
// of the code used other than OpenSSL. If you modify file(s) with this
// exception, you may extend this exception to your version of the
// file(s), but you are not obligated to do so. If you do not wish to do
// so, delete this exception statement from your version. If you delete
// this exception statement from all source files in the program, then
// also delete it here.
//
// Ported from: (none; mosh-rs only, PLAN.md section 13.4)

//! Installing `mosh-server` on a host that has none (mosh-rs only, PLAN.md
//! section 13.4): the remote command that finds a server or reports that
//! there is none, the question to the user, the checked download, and the
//! remote command that installs the server and starts it.

use flate2::read::GzDecoder;
use mosh_platform::{errln, errp, process};
use sha2::{Digest, Sha256};
use std::io::{IsTerminal, Read, Write};
use std::process::{Command, Stdio};

use super::shell_quote;

/// The version this client installs: its own.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// SHA-256 of the `mosh-server` binaries of this release, as
/// `<target>=<hex>,...`. The release workflow builds the servers first and
/// sets this for the client build (`scripts/server-hashes.sh`). `None` in a
/// build from source.
const SERVER_SHA256: Option<&str> = option_env!("MOSH_RS_SERVER_SHA256");

/// Where `INSTALL` puts the server, as the remote shell reads it.
pub(super) const INSTALLED_SERVER: &str = "~/.local/bin/mosh-server";

/// Upper limit for the archive and for the unpacked server (both are around
/// 1 MB), so a bad download cannot fill the memory.
const MAX_BYTES: u64 = 64 << 20;

// The login shell of the remote user parses both scripts as one
// single-quoted word before `sh` runs them. They must stay on one line and
// hold no single quote, backslash or `!`, which fish or csh would change.

/// Runs the first `mosh-server` found, or prints the `MOSH NOSERVER` line.
const FIND: &str = concat!(
    r#"for s in "$(command -v mosh-server)" "$HOME/.local/bin/mosh-server" "#,
    r#"/usr/local/bin/mosh-server /opt/homebrew/bin/mosh-server; do "#,
    r#"if [ -f "$s" ] && [ -x "$s" ]; then exec "$s" "$@"; fi; done; "#,
    r#"echo "mosh-server: command not found"; "#,
    r#"echo "MOSH NOSERVER $(uname -s) $(uname -m)"; exit 127"#
);

/// Installs the server that arrives on stdin (`$1` is its size), then runs
/// it with the remaining arguments. PIPE is trapped because after a lost
/// connection the error message itself would end the shell before `clean`.
/// `ln` never replaces an existing file;
/// `mv -n` is for file systems without hard links.
const INSTALL: &str = concat!(
    r#"d=$HOME/.local/bin; f=$d/mosh-server; t=; n=$1; shift; "#,
    r#"clean() { [ -z "$t" ] || rm -f "$t"; }; trap clean EXIT; trap "exit 1" HUP INT TERM PIPE; "#,
    r#"no() { echo "mosh-server was not installed: $1"; exit 1; }; "#,
    r#"mkdir -p "$d" || no "cannot create $d (is the home directory read-only, or the disk full?)"; "#,
    r#"if [ -e "$f" ] || [ -L "$f" ]; then "#,
    r#"[ -x "$f" ] || no "$f already exists but is not a program this user can run (move it away, or check whether the home directory is mounted noexec)"; "#,
    r#"else t=$(mktemp "$d/.mosh-server.XXXXXX") || no "cannot write in $d (is it read-only, or the disk full?)"; "#,
    r#"cat >"$t" || no "cannot write to $d (is the disk full, or a quota reached?)"; "#,
    r#"[ "$(wc -c <"$t")" -eq "$n" ] || no "the transfer was interrupted"; "#,
    r#"chmod 755 "$t"; "$t" --version >/dev/null || "#,
    r#"no "the program does not run in $d (is the home directory mounted noexec, or the CPU of another type?)"; "#,
    r#"ln "$t" "$f" 2>/dev/null || [ -x "$f" ] || mv -n "$t" "$f"; "#,
    r#"[ -x "$f" ] || no "cannot create $f"; "#,
    r#"echo "Installed $f"; clean; fi; exec "$f" "$@""#
);

/// The remote command for the default server: `mosh-server ARGS`, wherever
/// it is installed.
pub(super) fn find_server_command(server_args: &[String]) -> String {
    let find = shell_quote(&[FIND.to_string()]);
    format!("sh -c {find} mosh-server {}", shell_quote(server_args))
}

/// The system of a host without `mosh-server`, from its `MOSH NOSERVER`
/// line. The host wrote it, so it is cleaned before it is shown and never
/// used in a URL or a command.
pub(super) struct Host {
    system: String,
}

impl Host {
    /// `MOSH NOSERVER <uname -s> <uname -m>`
    pub(super) fn parse(line: &str) -> Option<Host> {
        let system = line.strip_prefix("MOSH NOSERVER ")?.trim();
        let system = system
            .chars()
            .filter(|c| c.is_ascii_graphic() || *c == ' ')
            .take(60)
            .collect();
        Some(Host { system })
    }

    /// The release target for this system, as `scripts/install.sh` picks it.
    fn target(&self) -> Option<&'static str> {
        Some(match self.system.as_str() {
            "Linux x86_64" => "x86_64-unknown-linux-musl",
            "Linux aarch64" | "Linux arm64" => "aarch64-unknown-linux-musl",
            "Linux armv7l" | "Linux armv8l" => "armv7-unknown-linux-musleabihf",
            "Linux armv6l" => "arm-unknown-linux-musleabihf",
            "Darwin arm64" => "aarch64-apple-darwin",
            "Darwin x86_64" => "x86_64-apple-darwin",
            _ => return None,
        })
    }
}

/// How the user answered the question whether to install.
enum Consent {
    /// `--install-server`, or yes to the question.
    Given,
    /// Anything but yes.
    Refused,
    /// stdin is not a terminal, so nobody was asked.
    CannotAsk,
}

fn consent(in_advance: bool, plan: &str) -> Consent {
    if in_advance {
        errp!("{plan}");
        return Consent::Given;
    }
    if !std::io::stdin().is_terminal() {
        return Consent::CannotAsk;
    }
    errp!("{plan}Install it and connect? [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    match answer.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => Consent::Given,
        _ => Consent::Refused,
    }
}

/// The server to send, and the remote command that installs and runs it.
pub(super) struct Install {
    /// The program, which `command` reads from stdin.
    pub(super) server: Vec<u8>,
    /// The remote command.
    pub(super) command: String,
}

/// Ask whether to install on `userhost`, then download and check the server.
/// `Err` is the message to exit with.
pub(super) fn prepare(
    argv0: &str,
    userhost: &str,
    host: &Host,
    in_advance: bool,
    cmdline: &[String],
    server_args: &[String],
) -> Result<Install, String> {
    let not_found = format!("{argv0}: Did not find mosh server startup message. (Have you installed mosh on your server?)\n");
    let system = &host.system;
    let Some(target) = host.target() else {
        return Err(format!("{not_found}{argv0}: mosh-rs has no mosh-server to install on this system ({system}). Install mosh there with its package manager, or build mosh-rs from source.\n"));
    };

    let releases = std::env::var("MOSH_RS_RELEASES_URL")
        .unwrap_or_else(|_| format!("{}/releases", env!("CARGO_PKG_REPOSITORY")));
    let name = format!("mosh-rs-v{VERSION}-{target}");
    let url = format!("{releases}/download/v{VERSION}/{name}.tar.gz");
    let check = match SERVER_SHA256 {
        Some(_) => "the SHA-256 built into this mosh",
        None => "the .sha256 file next to the download. This mosh was built from\n             source and has no built-in SHA-256, so a damaged download is\n             noticed but a tampered release is not",
    };
    let plan = format!(
        "{argv0}: {userhost} ({system}) has no mosh-server. mosh-rs can install one for your user, without root:
  install:   mosh-server {VERSION} as ~/.local/bin/mosh-server on {userhost}
  download:  {url}
             (by this computer, then sent through ssh)
  check:     {check}
  Nothing else on the host is changed. ssh logs in a second time to do it.
"
    );
    match consent(in_advance, &plan) {
        Consent::Given => {}
        Consent::Refused => return Err(format!("{argv0}: Nothing was installed.\n")),
        Consent::CannotAsk => {
            let again: Vec<String> = [argv0, "--install-server"]
                .into_iter()
                .chain(cmdline.iter().map(String::as_str))
                .map(quote_for_display)
                .collect();
            return Err(format!("{not_found}{argv0}: To install mosh-server {VERSION} as ~/.local/bin/mosh-server on {userhost} (no root needed) and connect, run:\n  {}\n", again.join(" ")));
        }
    }

    let failed = |why: String| format!("{argv0}: {why}. Nothing was installed.\n");
    let archive = fetch(&url).map_err(failed)?;
    if SERVER_SHA256.is_none() {
        let published = fetch(&format!("{url}.sha256")).map_err(failed)?;
        let published = String::from_utf8_lossy(&published);
        let want = published.split_whitespace().next().unwrap_or("");
        verify(&format!("{name}.tar.gz"), &archive, want).map_err(failed)?;
    }
    let server = unpack_server(&archive, &format!("{name}/mosh-server"))
        .ok_or_else(|| failed(format!("{url} holds no mosh-server")))?;
    if let Some(list) = SERVER_SHA256 {
        let want = list
            .split(',')
            .find_map(|entry| entry.strip_prefix(target)?.strip_prefix('='))
            .ok_or_else(|| failed(format!("this mosh has no SHA-256 for {target}")))?;
        verify(&format!("mosh-server from {url}"), &server, want).map_err(failed)?;
    }

    let mut args = vec![server.len().to_string()];
    args.extend_from_slice(server_args);
    let install = shell_quote(&[INSTALL.to_string()]);
    let command = format!("sh -c {install} mosh-server {}", shell_quote(&args));
    Ok(Install { server, command })
}

/// Quote a word of a command line shown to the user, only when it needs it.
fn quote_for_display(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_=+:,./@%\\".contains(c);
    if !word.is_empty() && word.chars().all(plain) && (cfg!(windows) || !word.contains('\\')) {
        word.to_string()
    } else {
        process::proxy_command_quote(word)
    }
}

/// Download `url` with curl, or wget when there is no curl. Their error
/// messages go to the user.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let curl: &[&str] = &[
        "-fsSL",
        "--connect-timeout",
        "20",
        "--speed-limit",
        "100",
        "--speed-time",
        "30",
    ];
    let wget: &[&str] = &["-q", "-T", "30", "-O", "-"];
    for (program, args) in [("curl", curl), ("wget", wget)] {
        let child = Command::new(program)
            .args(args)
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("cannot run {program}: {e}")),
        };
        let mut data = Vec::new();
        let read = match child.stdout.take() {
            Some(out) => out.take(MAX_BYTES).read_to_end(&mut data),
            None => Ok(0),
        };
        // The pipe is closed now, so a download over the limit ends too.
        let done = child.wait().is_ok_and(|status| status.success());
        return match read {
            Ok(_) if done => Ok(data),
            _ => Err(format!("could not download {url}")),
        };
    }
    Err("this computer has neither curl nor wget to download with".to_string())
}

fn verify(what: &str, data: &[u8], want: &str) -> Result<(), String> {
    let got: String = Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if got == want {
        return Ok(());
    }
    errln!("SHA-256 expected: {want}\nSHA-256 received: {got}");
    Err(format!(
        "{what} is not the expected file: it is damaged or was changed"
    ))
}

/// The contents of the file `path` in a .tar.gz: 512-byte headers with the
/// name at 0 and the octal size at 124, each followed by the data, padded.
fn unpack_server(archive: &[u8], path: &str) -> Option<Vec<u8>> {
    let mut tar = GzDecoder::new(archive).take(MAX_BYTES);
    loop {
        let mut header = [0u8; 512];
        tar.read_exact(&mut header).ok()?;
        let field = |from: usize, to: usize| {
            let text = String::from_utf8_lossy(&header[from..to]);
            text.split('\0').next().unwrap_or("").trim().to_string()
        };
        let size = u64::from_str_radix(&field(124, 136), 8).ok()?;
        let mut data = Vec::new();
        (&mut tar).take(size).read_to_end(&mut data).ok()?;
        if data.len() as u64 != size {
            return None;
        }
        if field(0, 100) == path {
            return Some(data);
        }
        let padding = size.next_multiple_of(512) - size;
        std::io::copy(&mut (&mut tar).take(padding), &mut std::io::sink()).ok()?;
    }
}
