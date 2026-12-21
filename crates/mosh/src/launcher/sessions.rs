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
// Ported from: (new; no upstream equivalent, PLAN.md section 13.1)

//! `mosh --ls HOST`: runs `mosh-server ls` there and prints the answer
//! (PLAN.md 13.1). `mosh --attach` needs no code here: it is a normal start
//! whose server arguments begin with `attach`.

use mosh_platform::{errln, outln, process, tty};
use std::io::IsTerminal;
use std::process::{exit, Command, Stdio};

use super::{perl_errstr, shell_quote, DIE};
use crate::printable;

/// Where and how to run the remote command.
pub struct Remote<'a> {
    /// The user's ssh command, split into words.
    pub ssh: &'a [String],
    /// `[user@]host`.
    pub userhost: &'a str,
    /// The user's server command.
    pub server: &'a str,
    /// `--family` in lower case.
    pub family: &'a str,
    /// `--local`: no ssh.
    pub local: bool,
}

/// Prints the sessions on a host; never returns.
pub fn list(argv0: &str, remote: &Remote) -> ! {
    // Always with a width: a server that does not know `ls` prints its usage
    // when it gets three arguments, but would take a lone `ls` for an
    // address to bind and start a session.
    let width = match tty::window_size() {
        Ok((cols, _)) if std::io::stdout().is_terminal() => cols,
        _ => 0,
    };
    let args = ["ls", "--width", &width.to_string()].map(String::from);
    let command = format!("{} {}", remote.server, shell_quote(&args));

    let mut cmd;
    if remote.local {
        cmd = Command::new(process::path_bshell());
        cmd.arg("-c").arg(&command);
    } else {
        cmd = Command::new(&remote.ssh[0]);
        cmd.args(&remote.ssh[1..]).arg("-n");
        match remote.family {
            "inet" => cmd.arg("-4"),
            "inet6" => cmd.arg("-6"),
            _ => &mut cmd,
        };
        cmd.arg(remote.userhost).arg("--").arg(&command);
    }
    let output = match cmd.stderr(Stdio::inherit()).output() {
        Ok(output) => output,
        Err(e) => {
            errln!("{argv0}: Cannot exec ssh: {}", perl_errstr(&e));
            exit(DIE)
        }
    };
    // Titles come from whatever runs on the host.
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        outln!("{}", printable(line));
    }
    let code = output.status.code().unwrap_or(DIE);
    // 1 is what a server that does not know `ls` exits with; ours exits
    // with 2 after saying what is wrong, and ssh with 255.
    if code == 1 {
        errln!("{argv0}: {}", TOO_OLD);
    }
    exit(code)
}

/// Shown when the server printed its usage instead of doing what was asked.
pub const TOO_OLD: &str =
    "The mosh-server on that host cannot list or attach to sessions; it needs mosh-rs 0.2 or later.";
