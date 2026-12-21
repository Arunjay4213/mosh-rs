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

//! `mosh-server ls` and `mosh-server attach [SESSION]`: short-lived commands,
//! normally run over ssh, that ask the user's running sessions through their
//! control sockets (PLAN.md 13.1).

use mosh_network::Connection;
use mosh_platform::control::{parse_session, read_answer, Probe, SocketDir};
use mosh_platform::{errln, outln, outp};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io;

use super::{get_ssh_ip, getopt, sys, STDIN_FILENO};
use crate::printable;

/// What one session answered: its `name=value` lines.
struct Answer(HashMap<String, String>);

impl Answer {
    /// `Err` holds the session's error text; an empty answer means that it
    /// ended while it was asked.
    fn parse(text: &str) -> Result<Answer, String> {
        let mut lines = text.lines();
        match lines.next() {
            Some("ok") => Ok(Answer(
                lines
                    .filter_map(|l| l.split_once('='))
                    .map(|(k, v)| (k.to_string(), printable(v)))
                    .collect(),
            )),
            Some(line) => Err(printable(line.strip_prefix("error ").unwrap_or(line))),
            None => Err("the session has just ended".to_string()),
        }
    }

    fn text(&self, name: &str) -> &str {
        self.0.get(name).map_or("", String::as_str)
    }

    /// Milliseconds since something happened.
    fn ago(&self, name: &str) -> u64 {
        self.text(name).parse().unwrap_or(u64::MAX)
    }

    /// The title the program set, else the program.
    fn title(&self) -> &str {
        match self.text("title") {
            "" => self.text("command"),
            title => title,
        }
    }
}

/// Every session of this user; `None` for one that does not answer (its
/// process is stopped, for example).
fn sessions() -> io::Result<Vec<(u32, Option<Answer>)>> {
    let Some(dir) = SocketDir::open(false)? else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for (id, probe) in dir.sessions("list")? {
        match probe {
            Probe::Live(stream) => match read_answer(stream) {
                // One that ended meanwhile answers nothing.
                Ok(text) if text.is_empty() => {}
                Ok(text) => found.push((id, Answer::parse(&text).ok())),
                Err(_) => found.push((id, None)),
            },
            Probe::Busy => found.push((id, None)),
            Probe::Dead => {}
        }
    }
    Ok(found)
}

/// `5s ago`, `12m ago`, `3h ago`, `9d ago`.
fn ago(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s ago"),
        60..=3599 => format!("{}m ago", s / 60),
        3600..=172_799 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86400),
    }
}

/// The start of `s` that fits in `width` columns.
fn cut(s: &str, width: usize) -> &str {
    let mut used = 0;
    for (i, c) in s.char_indices() {
        // 0, 1 or 2; -1 (unprintable) was filtered out by `printable`
        used += mosh_terminal::wcwidth::wcwidth(c as u32).max(0) as usize;
        if used > width {
            return &s[..i];
        }
    }
    s
}

/// `mosh-server ls [--width COLUMNS]` (0 for no limit). Errors exit with 2,
/// so that the launcher can tell them from an older server's usage (1).
pub fn ls(args: &[OsString]) -> i32 {
    let width = match args {
        [] => usize::MAX,
        [name, value] if name == "--width" => value
            .to_str()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v != 0)
            .unwrap_or(usize::MAX),
        _ => {
            errln!("Usage: mosh-server ls [--width COLUMNS]");
            return 2;
        }
    };
    let sessions = match sessions() {
        Ok(sessions) => sessions,
        Err(e) => {
            errln!("mosh-server: cannot list sessions: {e}");
            return 2;
        }
    };
    if sessions.is_empty() {
        outln!("No mosh sessions to attach to.");
        return 0;
    }
    let line = |id: &str, state: &str, size: &str, started: &str, active: &str, title: &str| {
        let columns = format!("{id:<8} {state:<9} {size:<8} {started:<8} {active:<8} ");
        let line = format!("{columns}{title}");
        outln!("{}", cut(&line, width).trim_end());
    };
    line("SESSION", "STATE", "SIZE", "STARTED", "ACTIVE", "TITLE");
    for (id, answer) in sessions {
        let id = id.to_string();
        let Some(a) = answer else {
            line(&id, "no answer", "", "", "", "");
            continue;
        };
        line(
            &id,
            a.text("state"),
            a.text("size"),
            &ago(a.ago("started")),
            &ago(a.ago("active")),
            a.title(),
        );
        if !a.text("waiting").is_empty() {
            let text = format!("{:9}WAITING FOR YOU: {}", "", a.text("waiting"));
            outln!("{}", cut(&text, width));
        }
    }
    0
}

/// The session `wanted` names, or the one typed into last.
fn choose(wanted: Option<&str>) -> Result<(u32, String), String> {
    let sessions = sessions().map_err(|e| format!("cannot look for sessions: {e}"))?;
    if sessions.is_empty() {
        return Err("no mosh session is running here that can be attached to".to_string());
    }
    let Some(wanted) = wanted else {
        return sessions
            .iter()
            .filter_map(|(id, a)| a.as_ref().map(|a| (a.ago("typed"), id, a)))
            .min_by_key(|(typed, id, _)| (*typed, std::cmp::Reverse(**id)))
            .map(|(_, id, a)| (*id, a.title().to_string()))
            .ok_or_else(|| "no session answers".to_string());
    };
    let known = sessions
        .iter()
        .map(|(id, _)| id.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let found =
        parse_session(wanted).and_then(|wanted| sessions.iter().find(|(id, _)| *id == wanted));
    match found {
        Some((id, Some(a))) => Ok((*id, a.title().to_string())),
        Some((id, None)) => Err(format!("session {id} does not answer")),
        None => Err(format!(
            "there is no session {} (running: {known})",
            printable(wanted)
        )),
    }
}

/// `mosh-server attach [SESSION] [new] [-s] [-i LOCALADDR] [-p PORT[:PORT2]] ...`:
/// prints the `MOSH CONNECT` line of a new endpoint of a running session.
/// Takes the arguments of `new`, because mosh.pl puts them after whatever
/// `--server` holds; the ones that only matter to a new session are ignored.
/// `args[0]` is `attach`.
pub fn attach(args: &[OsString], has_command: bool) -> i32 {
    match try_attach(args, has_command) {
        Ok(()) => 0,
        Err(e) => {
            errln!("mosh-server: {e}");
            1
        }
    }
}

fn try_attach(args: &[OsString], has_command: bool) -> Result<(), String> {
    if has_command {
        return Err("attach takes no command: the session already runs one".to_string());
    }
    let mut options = args.to_vec();
    let wanted = match args.get(1).map(|a| a.to_string_lossy().into_owned()) {
        Some(a) if a != "new" && !a.starts_with('-') => {
            options.remove(1);
            Some(a)
        }
        _ => None,
    };
    let mut ip: Option<String> = None;
    let mut ports: Option<String> = None;
    getopt(&options, "@:i:p:c:svl:", |opt, optarg| {
        let optarg = optarg.map(|a| a.to_string_lossy().into_owned());
        match opt {
            'i' => ip = optarg,
            'p' => ports = optarg,
            's' => ip = Some(get_ssh_ip()).filter(|ip| !ip.is_empty()),
            _ => {}
        }
    });
    if let Some(ports) = &ports {
        if !Connection::parse_portrange(ports, &mut 0, &mut 0) {
            // The launcher looks for these words.
            return Err(format!("Bad UDP port range ({})", printable(ports)));
        }
    }

    let (id, title) = choose(wanted.as_deref())?;
    let request = format!(
        "attach {} {}",
        ip.as_deref().unwrap_or("-"),
        ports.as_deref().unwrap_or("-")
    );
    let gone = || format!("session {id} has just ended");
    let probe = SocketDir::open(false)
        .and_then(|dir| dir.map(|dir| dir.ask(id, &request)).transpose())
        .map_err(|e| format!("cannot reach session {id}: {e}"))?;
    let text = match probe {
        Some(Probe::Live(stream)) => {
            read_answer(stream).map_err(|_| format!("session {id} does not answer"))?
        }
        Some(Probe::Busy) => return Err(format!("session {id} does not answer")),
        Some(Probe::Dead) | None => return Err(gone()),
    };
    let answer = Answer::parse(&text).map_err(|e| format!("cannot attach to session {id}: {e}"))?;

    errln!("Attaching to session {id} ({title}).");
    /* As in run_server: typeahead may have been echoed on this line. */
    if sys::isatty(STDIN_FILENO) {
        outp!("\r\n\n");
    }
    outln!(
        "MOSH CONNECT {} {}",
        answer.text("port"),
        answer.text("key")
    );
    Ok(())
}
