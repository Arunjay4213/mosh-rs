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

//! `mosh --ls HOST` and `mosh --kill HOST SESSION`: run `mosh-server ls` or
//! `mosh-server kill` there and print the answer (PLAN.md 13.1). `mosh
//! --attach` needs no code here: it is a normal start whose server arguments
//! begin with `attach`.

use mosh_platform::{errln, outln, process, tty};
use std::io::{BufRead, BufReader, IsTerminal};
use std::process::{exit, Command, Stdio};

use super::{bootstrap, perl_errstr, server_command, shell_quote, Opt, DIE};
use crate::printable;

/// Where and how to run the remote command.
pub struct Remote<'a> {
    /// The user's ssh command, split into words.
    pub ssh: &'a [String],
    /// `[user@]host`.
    pub userhost: &'a str,
    /// The user's server command, if one was given.
    pub server: Option<&'a str>,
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
    run(
        argv0,
        remote,
        &["ls", "--width", &width.to_string()],
        Stdio::null(),
    )
}

/// Ends a session; never returns. The server asks first if it is attached,
/// and reads the answer from this command's input.
pub fn kill(argv0: &str, remote: &Remote, session: &str) -> ! {
    // Three arguments, for the same reason.
    run(
        argv0,
        remote,
        &["kill", "--session", session],
        Stdio::inherit(),
    )
}

/// Runs `mosh-server ARGS` on the host and prints what it says.
fn run(argv0: &str, remote: &Remote, args: &[&str], stdin: Stdio) -> ! {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let command = server_command(remote.server, remote.local, &args);

    let mut cmd;
    if remote.local {
        cmd = Command::new(process::path_bshell());
        cmd.arg("-c").arg(&command);
    } else {
        cmd = Command::new(&remote.ssh[0]);
        cmd.args(&remote.ssh[1..]);
        match remote.family {
            "inet" => cmd.arg("-4"),
            "inet6" => cmd.arg("-6"),
            _ => &mut cmd,
        };
        cmd.arg(remote.userhost).arg("--").arg(&command);
    }
    let mut child = match cmd.stdin(stdin).stdout(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(e) => {
            errln!("{argv0}: Cannot exec ssh: {}", perl_errstr(&e));
            exit(DIE)
        }
    };
    // Line by line, because `kill` may wait for an answer. Titles come from
    // whatever runs on the host.
    let mut answer = BufReader::new(child.stdout.take().expect("stdout is a pipe"));
    let mut line = Vec::new();
    while matches!(answer.read_until(b'\n', &mut line), Ok(n) if n > 0) {
        let text = String::from_utf8_lossy(&line);
        if bootstrap::Host::parse(&text).is_some() {
            let _ = child.wait();
            errln!("{argv0}: {}", no_server(remote.userhost));
            exit(DIE)
        }
        outln!("{}", printable(text.trim_end()));
        line.clear();
    }
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(DIE);
    // 1 is what a server that does not know the command exits with; ours
    // exits with 2 after saying what is wrong, and ssh with 255.
    if code == 1 {
        errln!("{argv0}: {}", TOO_OLD);
    }
    exit(code)
}

/// `s` as one word of a command that the user can paste into a shell.
pub fn word(s: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./_-".contains(c);
    if !s.is_empty() && s.chars().all(plain) {
        s.to_string()
    } else if cfg!(windows) {
        format!("\"{s}\"")
    } else {
        shell_quote(&[s.to_string()])
    }
}

/// The options the user gave, except the ones that choose what to do, to
/// repeat them in the command that comes back to the session.
pub fn options_text(opts: &[Opt]) -> String {
    let mut text = String::new();
    let once = ["attach", "install-server"];
    for opt in opts.iter().filter(|o| !once.contains(&o.name)) {
        let (dashes, equals) = if opt.name.len() == 1 {
            ("-", " ")
        } else {
            ("--", "=")
        };
        let no = if opt.negated { "no-" } else { "" };
        text += &format!(" {dashes}{no}{}", opt.name);
        if !opt.value.is_empty() {
            text += &format!("{equals}{}", word(&opt.value));
        }
    }
    text
}

/// Shown when no server was found on the host (PLAN.md 13.4).
pub fn no_server(userhost: &str) -> String {
    format!("There is no mosh-server on {userhost}, so no session to go back to. If a session was started with --server, give the same --server here.")
}

/// Shown when the server printed its usage instead of doing what was asked.
pub const TOO_OLD: &str =
    "The mosh-server on that host cannot list, attach to or end sessions; it needs mosh-rs 0.2 or later.";
