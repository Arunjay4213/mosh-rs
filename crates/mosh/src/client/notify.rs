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
// Ported from: (new; mosh-rs extension, no upstream equivalent)

//! Showing notifications to the user (mosh-rs, PLAN.md 13.3): the sequence
//! the host terminal understands, and the user's own command.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::process::{Child, Command, Stdio};

use mosh_terminal::notification::encode_base64;
use mosh_terminal::Notification;

/// How the host terminal is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// Not at all.
    Off,
    /// Only a bell.
    Bell,
    /// `OSC 9 ; text`.
    Osc9,
    /// `OSC 777 ; notify ; title ; body`.
    Osc777,
    /// The same and a bell, for terminals that may ignore it.
    Osc777AndBell,
    /// Kitty's OSC 99.
    Osc99,
}

/// The commands that run at the same time, at most.
const MAX_RUNNING: usize = 4;
/// The commands that wait for one of those to end, at most: as many as an
/// outage can deliver at once (8 and the "N more" line).
const MAX_WAITING: usize = 9;

/// Shows notifications on the host terminal and runs the user's command.
pub struct Notifier {
    form: Form,
    /// Inside tmux, which passes the sequence on if `allow-passthrough` is on.
    tmux: bool,
    host: String,
    command: Option<OsString>,
    running: Vec<Child>,
    waiting: VecDeque<Command>,
    bells: u32,
    shown: u64,
}

impl Notifier {
    /// From the environment: `MOSH_NOTIFY` (a mode, or `auto` to choose by
    /// the terminal's name) and `MOSH_NOTIFY_COMMAND`. Err: an unknown mode.
    pub fn new(host: &str) -> Result<Notifier, String> {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let form = match var("MOSH_NOTIFY").as_str() {
            "" | "auto" => form_for_terminal(var),
            "off" => Form::Off,
            "bell" => Form::Bell,
            "osc9" => Form::Osc9,
            "osc777" => Form::Osc777,
            "osc99" => Form::Osc99,
            other => return Err(format!("Unknown notification mode {other}.")),
        };
        let command = std::env::var_os("MOSH_NOTIFY_COMMAND").filter(|c| !c.is_empty());
        Ok(Notifier {
            form,
            tmux: !var("TMUX").is_empty(),
            host: host.to_string(),
            command,
            running: Vec::new(),
            waiting: VecDeque::new(),
            bells: 0,
            shown: 0,
        })
    }

    /// Whether anything would be done with a notification.
    pub fn wanted(&self) -> bool {
        self.form != Form::Off || self.command.is_some()
    }

    /// The remote terminal's bell count is now this. The bell itself is part
    /// of the frame; only the command is run here.
    pub fn bell(&mut self, count: u32) {
        if count != self.bells {
            self.bells = count;
            self.run("bell", "", "");
        }
    }

    /// What to write to the host terminal for new notifications: first how
    /// many were not kept, then the others, oldest first.
    pub fn show(&mut self, missed: u64, notifications: VecDeque<Notification>) -> Vec<u8> {
        let more = match missed {
            0 => None,
            1 => Notification::new("mosh", "1 more notification"),
            n => Notification::new("mosh", &format!("{n} more notifications")),
        };
        let mut out = Vec::new();
        for n in more.into_iter().chain(notifications) {
            out.extend(self.sequence(&n));
            self.run("notification", &n.title, &n.body);
        }
        out
    }

    fn sequence(&mut self, n: &Notification) -> Vec<u8> {
        self.shown += 1;
        let (osc, bell) = match self.form {
            Form::Off => return Vec::new(),
            Form::Bell => return b"\x07".to_vec(),
            Form::Osc9 => (osc_9(n), false),
            Form::Osc777 => (osc_777(n), false),
            Form::Osc777AndBell => (osc_777(n), true),
            Form::Osc99 => (osc_99(n, self.shown), false),
        };
        let mut out = if self.tmux {
            // tmux drops it unless the user allows passthrough, but always
            // forwards a bell.
            format!("\x1bPtmux;{}\x1b\\\x07", osc.replace('\x1b', "\x1b\x1b"))
        } else {
            osc
        };
        if bell && !self.tmux {
            out.push('\x07');
        }
        out.into_bytes()
    }

    /// Queues the user's command. No shell and no arguments are involved: the
    /// text, which any remote program can choose, is only in its environment.
    fn run(&mut self, kind: &str, title: &str, body: &str) {
        let Some(program) = &self.command else {
            return;
        };
        let mut command = Command::new(program);
        command
            .env("MOSH_NOTIFY_KIND", kind)
            .env("MOSH_NOTIFY_TITLE", title)
            .env("MOSH_NOTIFY_BODY", body)
            .env("MOSH_NOTIFY_HOST", &self.host)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        self.waiting.push_back(command);
        if self.waiting.len() > MAX_WAITING {
            self.waiting.pop_front();
        }
    }

    /// Starts waiting commands and collects finished ones. A command that
    /// cannot be started is skipped: there is no good place to report it.
    pub fn run_commands(&mut self) {
        self.running
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
        while self.running.len() < MAX_RUNNING {
            let Some(mut command) = self.waiting.pop_front() else {
                break;
            };
            self.running.extend(command.spawn());
        }
    }

    /// Milliseconds until `run_commands` should be called again.
    pub fn wait_time(&self) -> i32 {
        if self.waiting.is_empty() {
            i32::MAX
        } else {
            100
        }
    }
}

/// The form for the terminal the environment names (PLAN.md 13.3). TERM comes
/// first: it is also right over ssh, and it is not inherited from another
/// terminal that this one was started from.
fn form_for_terminal(var: impl Fn(&str) -> String) -> Form {
    let set = |name: &str| !var(name).is_empty();
    let in_tmux = set("TMUX");
    match var("TERM").as_str() {
        "xterm-kitty" => return Form::Osc99,
        "xterm-ghostty" | "wezterm" => return Form::Osc777,
        t if t.starts_with("foot") => return Form::Osc777,
        "" | "linux" | "dumb" => return Form::Bell,
        t if t.starts_with("screen") && !in_tmux => return Form::Bell,
        _ => {}
    }
    match var("TERM_PROGRAM").as_str() {
        "iTerm.app" => return Form::Osc9,
        "ghostty" | "WezTerm" => return Form::Osc777,
        _ => {}
    }
    if var("LC_TERMINAL") == "iTerm2" {
        return Form::Osc9;
    }
    // Inside tmux, TERM names tmux; the outer terminal's own variables remain.
    if in_tmux {
        if set("KITTY_WINDOW_ID") {
            return Form::Osc99;
        }
        if set("GHOSTTY_RESOURCES_DIR") || set("WEZTERM_PANE") {
            return Form::Osc777;
        }
    }
    // Windows Terminal is one of these: its OSC 777 is off by default.
    Form::Osc777AndBell
}

fn osc_9(n: &Notification) -> String {
    let text = match (n.title.as_str(), n.body.as_str()) {
        (title, "") => title.to_string(),
        ("", body) => body.to_string(),
        (title, body) => format!("{title}: {body}"),
    };
    // `9;4;...` would be a progress bar.
    let space = if text.starts_with(|c: char| c.is_ascii_digit()) {
        " "
    } else {
        ""
    };
    format!("\x1b]9;{space}{text}\x1b\\")
}

fn osc_777(n: &Notification) -> String {
    let title = if n.title.is_empty() { "mosh" } else { &n.title };
    // `;` ends the title, and WezTerm cuts the body there.
    let text = |s: &str| s.replace(';', ",");
    format!("\x1b]777;notify;{};{}\x1b\\", text(title), text(&n.body))
}

fn osc_99(n: &Notification, number: u64) -> String {
    let id = format!("mosh-{}-{number}", std::process::id());
    let (title, body) = match n.title.as_str() {
        "" => (&n.body, ""),
        _ => (&n.title, n.body.as_str()),
    };
    let part = |done: u8, kind: &str, text: &str| {
        let text = encode_base64(text.as_bytes());
        format!("\x1b]99;i={id}:d={done}:e=1:p={kind};{text}\x1b\\")
    };
    match body {
        "" => part(1, "title", title),
        _ => part(0, "title", title) + &part(1, "body", body),
    }
}
