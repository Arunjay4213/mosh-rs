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
// Ported from: upstream/src/frontend/stmclient.h, upstream/src/frontend/stmclient.cc

//! `STMClient`: the client's terminal setup, event loop, keyboard handling
//! (including the escape key), and rendering. Port of upstream
//! `src/frontend/stmclient.{h,cc}`, in upstream's order.
//!
//! Upstream's exceptions are `Result`s: the loop body returns the
//! transport's `Error`, and `main` handles it as upstream's catch clauses
//! do. The saved terminal state lives in a thread-local, not in the struct,
//! so the panic hook (`restore_terminal_after_panic`) can reach it.
//! PLAN 9.5: every non-empty frame is wrapped in synchronized output.
//!
//! mosh-rs scrollback (PLAN.md 6.4, 6.5), not in upstream, only when asked
//! for (`MOSH_SCROLLBACK=1`, which `mosh --scrollback` sets): the client
//! sends the capability and starts in the alternate screen exactly as
//! upstream. When the first frame arrives it decides: if the server
//! announced scrollback, it leaves the alternate screen, moves what the host
//! showed above the cursor into the host's history, and from then on draws
//! on the main screen, where history lines are injected at the top and
//! scrolled into the host's history before each frame; otherwise it stays in
//! the alternate screen and shows a notice. A server's first frame can
//! predate the capability (the client's first datagrams lost), so an
//! announcement in a later frame still switches to scrollback mode then.

use mosh_platform::{errln, errp, outp};
use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use mosh_network::{freeze_timestamp, timestamp, Error, Transport};
use mosh_platform::locale::{get_ctype, is_utf8_locale, locale_charset};
use mosh_platform::select::{Select, SIGCONT, SIGHUP, SIGINT, SIGPIPE, SIGTERM, SIGWINCH};
use mosh_platform::stdio::perror;
use mosh_platform::tty::{self, RawModeGuard};
use mosh_terminal::{
    Actions, CursorShape, Display, Emulator, Framebuffer, Hyperlink, KeyboardMode, Resize,
    UTF8Parser, UserByte,
};

mod leave;

use leave::ClientState;

use super::hostkeys::{HostKeys, Input, Key, KeyKind, ANSWER_TIMEOUT};
use super::notify::Notifier;
use super::path::{Notice, Path};
use super::terminaloverlay::{swprintf128, DisplayPreference, OverlayManager};
use crate::statesync::{
    ClientCapabilities, Complete, ReceivedNotifications, ReceivedScrollback, UserStream,
};

type NetworkType = Transport<UserStream, Complete>;

thread_local! {
    /// Upstream's `saved_termios`/`raw_termios` (as the platform guard),
    /// plus `display.close()`, while the terminal is in raw mode.
    static TERMINAL: RefCell<Option<(RawModeGuard, Vec<u8>)>> = const { RefCell::new(None) };
}

/// Called by the panic hook: leave the alternate screen and restore the
/// terminal driver state, so the panic message lands on a sane terminal.
/// Does nothing when the terminal is not in raw mode.
pub fn restore_terminal_after_panic() {
    TERMINAL.with(|t| {
        if let Ok(mut t) = t.try_borrow_mut() {
            if let Some((guard, close)) = t.take() {
                let _ = tty::write_all_stdout(&close);
                let _ = tty::raw_mode_off(guard);
            }
        }
    });
}

fn with_guard(f: impl FnOnce(&RawModeGuard) -> std::io::Result<()>) -> std::io::Result<()> {
    TERMINAL.with(|t| match &*t.borrow() {
        Some((guard, _)) => f(guard),
        None => Ok(()),
    })
}

/// `swrite( STDOUT_FILENO, ... )`: report a failed write, as upstream.
fn swrite(bytes: &[u8]) {
    if let Err(e) = tty::write_all_stdout(bytes) {
        perror("write", &e);
    }
}

/// PLAN 9.5: synchronized output around each non-empty render.
fn swrite_frame(diff: &[u8]) {
    if diff.is_empty() {
        return;
    }
    let mut out = Vec::with_capacity(diff.len() + 16);
    out.extend_from_slice(b"\x1b[?2026h");
    out.extend_from_slice(diff);
    out.extend_from_slice(b"\x1b[?2026l");
    swrite(&out);
}

/// mosh-rs scrollback: the client's scrollback mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scrollback {
    /// Not asked for, or the server does not support it: upstream behavior.
    Off,
    /// Asked for; the first frame has not arrived, so the client is in the
    /// alternate screen as upstream and does not know the server yet.
    Pending,
    /// The server announced scrollback: the client draws on the main screen.
    On,
}

/// mosh-rs: how long a notice about a missing feature stays (ms).
const NOTICE_MS: u64 = 5000;
const SCROLLBACK_NOTICE: &str = "Server does not support scrollback; using the alternate screen.";

/// mosh-rs scrollback: erases the host screen without moving it into the
/// host's history (see `Display::host_history`), leaving the cursor at home.
const ERASE_SCREEN_KEEP_HISTORY: &[u8] = b"\x1b[0m\x1b[H\x1b[K\x1b[2;1H\x1b[J\x1b[H";

/// mosh-rs scrollback: `line`, as the server sent it, re-drawn as host rows
/// of `width` columns. It is fed to a one-row emulator, so every row that
/// leaves it (a line wider than the host wraps) and the last row come out of
/// mosh's own renderer: nothing the server sends reaches the host terminal
/// unparsed. At most `max_rows` rows are kept: the server's renderer never
/// writes a line feed, so a real line only wraps, but a hostile one could
/// make a row per byte (review G1). Returns the rows and whether the line
/// was cut.
fn host_rows(line: &[u8], width: usize, max_rows: usize) -> (Vec<String>, bool) {
    let mut emulator = Emulator::new(width.max(1), 1);
    emulator.get_fb_mut().ext.text_styles = true;
    emulator.get_fb_mut().set_scroll_capture(true);
    let mut parser = UTF8Parser::new();
    let mut actions = Actions::new();
    let mut rows = Vec::new();
    let mut cut = false;
    for &c in line {
        parser.input(c, &mut actions);
        for act in actions.iter() {
            act.act_on_terminal(&mut emulator);
        }
        actions.clear();
        rows.extend(emulator.get_fb_mut().take_scrolled_rows());
        if rows.len() >= max_rows {
            cut = true;
            break;
        }
    }
    /* replies (a line holding a terminal query) go nowhere */
    emulator.read_octets_to_host();
    if cut {
        rows.truncate(max_rows);
    } else {
        rows.push(emulator.get_fb_mut().get_rows()[0].clone());
    }
    (rows.iter().map(Display::render_scrolled_row).collect(), cut)
}

/// What one pass of the main loop asks `main` to do next.
#[derive(PartialEq, Eq)]
#[must_use]
enum Step {
    Continue,
    Break,
    ReturnFalse,
}

/// The client.
pub struct STMClient {
    ip: String,
    port: String,
    key: String,

    escape_key: i32,
    escape_pass_key: i32,
    escape_pass_key2: i32,
    escape_requires_lf: bool,
    escape_key_help: String,

    window_size: (u16, u16),

    local_framebuffer: Framebuffer,
    new_state: Framebuffer,
    overlays: OverlayManager,
    network: Option<NetworkType>,
    display: Display,

    connecting_notification: String,
    repaint_requested: bool,
    lf_entered: bool,
    quit_sequence_started: bool,
    clean_shutdown: bool,
    verbose: u32,

    sel: Select,

    /// mosh-rs scrollback: the mode, and the received lines (when asked for).
    scrollback: Scrollback,
    received: Option<Rc<RefCell<ReceivedScrollback>>>,
    /// mosh-rs scrollback: number of the next line expected, and the lost
    /// lines already shown as a notice line.
    next_line: u64,
    lost_shown: u64,
    /// mosh-rs: a notice about a missing feature, and when it goes away.
    notice: Option<(&'static str, u64)>,
    /// mosh-rs scrollback: the host screen was handed to the local shell
    /// (suspend); on resume, what it shows goes into the host's history.
    screen_given_away: bool,
    /// mosh-rs scrollback (PLAN.md 6.6): the host terminal is in its
    /// alternate screen because the server's program is in its own.
    host_alternate: bool,

    /// mosh-rs (PLAN.md 13.1): in use, or on the way out and how.
    state: ClientState,
    /// The local terminal can still be read.
    terminal_open: bool,
    /// mosh-rs (PLAN.md 13.3): the host terminal's keyboard mode and colours.
    host_keys: HostKeys,
    /// Input that arrived while the client waited for the host terminal's
    /// answers, before there was a network.
    typed_early: Vec<Input>,
    /// What the server was told last.
    announced: ClientCapabilities,
    /// The bytes the escape key arrived as, while `quit_sequence_started`.
    escape_bytes: Vec<u8>,
    /// mosh-rs notifications (PLAN.md 13.3).
    notifier: Notifier,
    received_notifications: Option<Rc<RefCell<ReceivedNotifications>>>,
    /// mosh-rs relay (PLAN.md 13.2): UDP or ssh.
    path: Path,
    /// The last "connecting" message shown: `connecting_notification`, or the
    /// relay's (mosh-rs), which can change.
    connecting_shown: String,
    /// mosh-rs relay: the "now over ssh" notice has yet to be shown.
    relay_notice_due: bool,
}

/// mosh-rs relay: how long the "now over ssh" notice stays (ms).
const RELAY_NOTICE_MS: u64 = 4000;

impl STMClient {
    fn still_connecting(&self) -> bool {
        /* Initially, network == NULL */
        self.network
            .as_ref()
            .is_some_and(|n| n.get_remote_state_num() == 0)
    }

    /// Exits with status 1 on an unknown prediction mode, as upstream.
    // Upstream's parameters plus the mosh-rs scrollback and notification ones.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        s_ip: &str,
        s_port: &str,
        s_key: &str,
        predict_mode: Option<&str>,
        s_verbose: u32,
        predict_overwrite: Option<&str>,
        scrollback: bool,
        notifier: Notifier,
    ) -> STMClient {
        let mut c = STMClient {
            ip: s_ip.to_string(),
            port: s_port.to_string(),
            key: s_key.to_string(),
            escape_key: 0x1E,
            escape_pass_key: '^' as i32,
            escape_pass_key2: '^' as i32,
            escape_requires_lf: false,
            escape_key_help: "?".to_string(),
            window_size: (0, 0),
            local_framebuffer: Framebuffer::new(1, 1),
            new_state: Framebuffer::new(1, 1),
            overlays: OverlayManager::new(),
            network: None,
            display: Display::new(true), /* use TERM environment var to initialize display */
            connecting_notification: String::new(),
            repaint_requested: false,
            lf_entered: false,
            quit_sequence_started: false,
            clean_shutdown: false,
            verbose: s_verbose,
            sel: Select::new(),
            scrollback: if scrollback {
                Scrollback::Pending
            } else {
                Scrollback::Off
            },
            received: None,
            next_line: 1,
            lost_shown: 0,
            notice: None,
            screen_given_away: false,
            host_alternate: false,
            state: ClientState::Running,
            terminal_open: true,
            host_keys: HostKeys::default(),
            typed_early: Vec::new(),
            announced: ClientCapabilities::default(),
            escape_bytes: Vec::new(),
            notifier,
            received_notifications: None,
            path: Path::new(None, None, false),
            connecting_shown: String::new(),
            relay_notice_due: false,
        };
        if let Some(predict_mode) = predict_mode {
            let pref = match predict_mode {
                "always" => DisplayPreference::Always,
                "never" => DisplayPreference::Never,
                "adaptive" => DisplayPreference::Adaptive,
                "experimental" => DisplayPreference::Experimental,
                _ => {
                    errln!("Unknown prediction mode {predict_mode}.");
                    std::process::exit(1);
                }
            };
            c.overlays
                .get_prediction_engine()
                .set_display_preference(pref);
        }
        if predict_overwrite == Some("yes") {
            c.overlays
                .get_prediction_engine()
                .set_predict_overwrite(true);
        }
        c
    }

    /// mosh-rs relay (PLAN.md 13.2): the mode and the ssh commands from the
    /// launcher, before `init`.
    pub fn set_relay(&mut self, mode: Option<&str>, commands: Option<&str>) {
        self.path = Path::new(mode, commands, self.verbose > 0);
    }

    /// mosh-rs relay: show that the session's way has changed.
    fn show_path(&mut self, notice: &Notice) {
        let title = match notice {
            Notice::OnRelay => "[mosh over ssh] ",
            Notice::OnUdp | Notice::NoRelay(_) => "[mosh] ",
        };
        if std::env::var_os("MOSH_TITLE_NOPREFIX").is_none() {
            self.overlays.set_title_prefix(title);
        }
        self.relay_notice_due = matches!(notice, Notice::OnRelay);
        let bar = self.overlays.get_notification_engine();
        match notice {
            Notice::OnRelay => {}
            Notice::OnUdp => bar.set_notification_string("", false, true),
            /* stays until UDP works */
            Notice::NoRelay(why) => {
                let message = format!("UDP does not get through, and ssh failed: {why}");
                bar.set_notification_string(&swprintf128(message), true, true);
            }
        }
    }

    /// mosh-rs relay: the bar's "now over ssh", once, and only when it does
    /// not cover the line the user is typing on.
    fn show_relay_notice(&mut self) {
        if !self.relay_notice_due
            || self.still_connecting()
            || self.local_framebuffer.ds.get_cursor_row() == 0
        {
            return;
        }
        self.relay_notice_due = false;
        let bar = self.overlays.get_notification_engine();
        bar.set_notification_string(
            "UDP does not get through; this session now runs over ssh.",
            false,
            false,
        );
        bar.expire_message_in(RELAY_NOTICE_MS);
    }

    /// Returns false if the terminal is gone. The kernel sends SIGCONT after
    /// SIGHUP when a window is closed, and upstream, which exits here, then
    /// leaves without waiting for the server.
    fn resume(&mut self) -> bool {
        /* Restore termios state */
        if let Err(e) = with_guard(|g| g.apply_raw()) {
            perror("tcsetattr", &e);
            return false;
        }

        /* mosh-rs: still set if the client was stopped from outside */
        let mut out = self.host_keys.off();
        /* Put terminal in application-cursor-key mode */
        out.extend(self.display.open());
        // mosh-rs scrollback: what the local shell printed while suspended
        // stays in the host's history; the repaint does not push it there.
        if self.scrollback == Scrollback::On && self.screen_given_away {
            out.extend(self.push_screen_to_history());
            self.screen_given_away = false;
        }
        swrite(&out);

        /* Flag that outer terminal state is unknown */
        self.repaint_requested = true;
        true
    }

    /// mosh-rs: shows a notice about a missing feature for a few seconds.
    fn show_notice(&mut self, notice: &'static str) {
        self.overlays
            .get_notification_engine()
            .set_notification_string(notice, true, false);
        self.notice = Some((notice, timestamp() + NOTICE_MS));
    }

    /// mosh-rs: takes the notice away, unless something else is shown by now.
    fn clear_notice(&mut self) {
        if let Some((notice, _)) = self.notice.take() {
            let notifications = self.overlays.get_notification_engine();
            if notifications.get_notification_string() == notice {
                notifications.set_notification_string("", false, true);
            }
        }
    }

    /// mosh-rs scrollback: from the cursor's row, one CR LF per screen row:
    /// the rows down to the cursor's scroll into the host's history (the
    /// rows below the cursor are taken as empty and do not), and the screen
    /// is ready for a repaint.
    fn push_screen_to_history(&self) -> Vec<u8> {
        b"\r\n".repeat(usize::from(self.window_size.1))
    }

    /// mosh-rs scrollback: the first frame has arrived, or a later one
    /// announced scrollback after the first did not; pick the mode.
    /// Returns what to write before that frame (in the same synchronized
    /// output).
    fn decide_scrollback(&mut self, announced: bool) -> Vec<u8> {
        if !announced {
            /* old server (or one with scrollback off): stay as upstream */
            self.scrollback = Scrollback::Off;
            self.show_notice(SCROLLBACK_NOTICE);
            return Vec::new();
        }
        self.scrollback = Scrollback::On;
        /* a late announcement: the old-server notice no longer applies */
        if self.notice.is_some_and(|(n, _)| n == SCROLLBACK_NOTICE) {
            self.clear_notice();
        }
        /* leave the alternate screen (the cursor goes back to where it was
        before mosh started) and keep the host's screen above the cursor */
        let mut out = self.close();
        self.display.set_host_history();
        out.extend(self.display.open());
        out.extend(self.push_screen_to_history());
        self.set_panic_close();
        self.repaint_requested = true;
        out
    }

    /// What gives the host terminal back: the keyboard mode first, because it
    /// belongs to the screen that `Display::close` may leave (mosh-rs, PLAN.md
    /// 13.3), then `Display::close`, and the host terminal's own cursor shape
    /// if the screen shows another one (mosh-rs, PLAN.md 9.21).
    fn close_bytes(&self) -> Vec<u8> {
        let mut out = self.host_keys.off_bytes();
        out.extend(self.display.close());
        if self.local_framebuffer.ds.cursor_shape != CursorShape::Default {
            out.extend_from_slice(b"\x1b[0 q");
        }
        out
    }

    /// `close_bytes`, for the caller to write now.
    fn close(&mut self) -> Vec<u8> {
        let out = self.close_bytes();
        self.host_keys.off();
        out
    }

    /// What the panic hook writes: `close()`, and with mosh-rs scrollback
    /// leaving the host's alternate screen if the client entered it.
    fn set_panic_close(&self) {
        let mut close = self.close_bytes();
        if self.host_alternate {
            close.extend_from_slice(b"\x1b[?1049l");
        }
        TERMINAL.with(|t| {
            if let Some((_, c)) = t.borrow_mut().as_mut() {
                *c = close;
            }
        });
    }

    /// mosh-rs scrollback (PLAN.md 6.4): the received history lines as host
    /// output, each written on the first row and scrolled into the host's
    /// history with a line feed on the last row, with a dim notice line
    /// where lines were lost. Updates `local_framebuffer` to what the host
    /// shows afterwards.
    fn inject_history(&mut self) -> Vec<u8> {
        let Some(received) = &self.received else {
            return Vec::new();
        };
        let (pending, lost) = {
            let mut r = received.borrow_mut();
            (r.take_pending(), r.lost())
        };
        let width = usize::from(self.window_size.0);
        // Dim (SGR 2), which mosh's emulator drops, so written directly:
        // ASCII, cut to the width, the rest of the row erased.
        let notice = |text: String| {
            let mut text = text;
            text.truncate(width.max(1));
            format!("\x1b[2m{text}\x1b[m\x1b[K")
        };
        let dropped = |n: u64| notice(format!("[mosh: {n} lines of history were dropped]"));
        // A line the server rendered at the frame's width wraps into at most
        // ceil(frame width / host width) + 1 host rows; at least 4, for lines
        // from before a resize to a narrower frame, and at most 1024.
        let frame_width = self.local_framebuffer.ds.get_width().max(1) as usize;
        let max_rows = (frame_width.max(width).div_ceil(width.max(1)) + 1).clamp(4, 1024);
        let mut rows: Vec<String> = Vec::new();
        for (index, line) in pending {
            if index > self.next_line {
                let n = index - self.next_line;
                rows.push(dropped(n));
                self.lost_shown += n;
            }
            let (line_rows, cut) = host_rows(&line, width, max_rows);
            rows.extend(line_rows);
            if cut {
                rows.push(notice(
                    "[mosh: the rest of a history line was dropped (too many rows)]".to_string(),
                ));
            }
            self.next_line = index + 1;
        }
        if lost > self.lost_shown {
            /* lines lost after the last one received */
            let n = lost - self.lost_shown;
            rows.push(dropped(n));
            self.lost_shown = lost;
            self.next_line += n;
        }
        if rows.is_empty() {
            return Vec::new();
        }

        let mut out = String::from("\x1b[?25l\x1b[0m");
        if !self.local_framebuffer.ds.get_hyperlink().empty() {
            out.push_str(&Hyperlink::default().osc8());
        }
        // The last row by clamping, not by number: the host may have been
        // resized after the client last read the window size, and a line
        // feed above the last row would not move row 1 into history.
        for row in &rows {
            out.push_str("\x1b[H");
            out.push_str(row);
            out.push_str("\x1b[9999;1H\n");
        }
        self.local_framebuffer.host_scrolled(rows.len());
        out.into_bytes()
    }

    /// Check the locale, put the terminal in raw mode, and read the escape key settings.
    pub fn init(&mut self) {
        if !is_utf8_locale() {
            let native_ctype = get_ctype();
            let native_charset = locale_charset();

            errp!(
                "mosh-client needs a UTF-8 native locale to run.\n\n\
                 Unfortunately, the client's environment ({}) specifies\n\
                 the character set \"{}\".\n\n",
                native_ctype.str(),
                native_charset
            );
            let _ = std::process::Command::new("locale").status();
            std::process::exit(1);
        }

        /* Verify terminal configuration, put terminal driver in raw mode */
        let guard = match tty::raw_mode_on() {
            Ok(g) => g,
            Err(e) => {
                perror("tcgetattr", &e);
                std::process::exit(1);
            }
        };
        TERMINAL.with(|t| *t.borrow_mut() = Some((guard, self.display.close())));

        /* Put terminal in application-cursor-key mode */
        swrite(&self.display.open());

        /* Add our name to window title */
        if std::env::var_os("MOSH_TITLE_NOPREFIX").is_none() {
            self.overlays.set_title_prefix("[mosh] ");
        }

        /* Set terminal escape key. */
        if let Some(escape_key_env) = std::env::var_os("MOSH_ESCAPE_KEY") {
            let escape_key_env = escape_key_env.as_encoded_bytes();
            if escape_key_env.len() == 1 {
                self.escape_key = i32::from(escape_key_env[0]);
                if self.escape_key > 0 && self.escape_key < 128 {
                    if self.escape_key < 32 {
                        /* If escape is ctrl-something, pass it with repeating the key without ctrl. */
                        self.escape_pass_key = self.escape_key + '@' as i32;
                    } else {
                        /* If escape is something else, pass it with repeating the key itself. */
                        self.escape_pass_key = self.escape_key;
                    }
                    if self.escape_pass_key >= 'A' as i32 && self.escape_pass_key <= 'Z' as i32 {
                        /* If escape pass is an upper case character, define optional version
                        as lower case of the same. */
                        self.escape_pass_key2 = self.escape_pass_key + 'a' as i32 - 'A' as i32;
                    } else {
                        self.escape_pass_key2 = self.escape_pass_key;
                    }
                } else {
                    self.escape_key = 0x1E;
                    self.escape_pass_key = '^' as i32;
                    self.escape_pass_key2 = '^' as i32;
                }
            } else if escape_key_env.is_empty() {
                self.escape_key = -1;
            } else {
                self.escape_key = 0x1E;
                self.escape_pass_key = '^' as i32;
                self.escape_pass_key2 = '^' as i32;
            }
        } else {
            self.escape_key = 0x1E;
            self.escape_pass_key = '^' as i32;
            self.escape_pass_key2 = '^' as i32;
        }

        /* There are so many better ways to shoot oneself into leg than
        setting escape key to Ctrl-C, Ctrl-D, NewLine, Ctrl-L or CarriageReturn
        that we just won't allow that. */
        if [0x03, 0x04, 0x0A, 0x0C, 0x0D].contains(&self.escape_key) {
            self.escape_key = 0x1E;
            self.escape_pass_key = '^' as i32;
            self.escape_pass_key2 = '^' as i32;
        }

        /* Adjust escape help differently if escape is a control character. */
        if self.escape_key > 0 {
            // Both keys are below 128 here, so they are ASCII characters.
            let pass_char = char::from(self.escape_pass_key as u8);
            let escape_pass_name = format!("\"{pass_char}\"");
            let escape_key_name = if self.escape_key < 32 {
                self.escape_requires_lf = false;
                format!("Ctrl-{pass_char}")
            } else {
                self.escape_requires_lf = true;
                format!("\"{}\"", char::from(self.escape_key as u8))
            };
            self.escape_key_help = format!(
                "Commands: Ctrl-Z suspends, \".\" quits, {escape_pass_name} gives literal {escape_key_name}"
            );
            self.overlays
                .get_notification_engine()
                .set_escape_key_string(&escape_key_name);
        }
        self.connecting_notification = swprintf128(format!(
            "Nothing received from server on UDP port {}.",
            self.port
        ));
    }

    /// Restore the screen and the terminal, and explain an unclean exit.
    pub fn shutdown(&mut self) {
        self.path.finish(); /* mosh-rs relay */

        /* Restore screen state */
        self.overlays
            .get_notification_engine()
            .set_notification_string("", false, true);
        self.overlays
            .get_notification_engine()
            .server_heard(timestamp());
        self.overlays.set_title_prefix("");
        self.output_new_frame();
        self.update_host();

        /* Restore terminal and terminal-driver state */
        let mut out = self.close();
        if self.scrollback == Scrollback::On && self.host_alternate {
            // mosh-rs scrollback: back to the host's main screen and the
            // cursor it saved there, as when the program ends over ssh.
            out.extend_from_slice(b"\x1b[?1049l");
            self.host_alternate = false;
        } else if self.scrollback == Scrollback::On {
            // mosh-rs scrollback: the final screen stays; the cursor goes to
            // the start of the row below it (its last non-blank row or the
            // cursor's row, whichever is lower).
            out.extend(self.cursor_below_screen());
        }
        swrite(&out);

        if let Some((guard, _)) = TERMINAL.with(|t| t.borrow_mut().take()) {
            if let Err(e) = tty::raw_mode_off(guard) {
                perror("tcsetattr", &e);
                std::process::exit(1);
            }
        }

        if self.still_connecting() {
            errp!(
                "\nmosh did not make a successful connection to {}:{}.\n\
                 Please verify that UDP port {} is not firewalled and can reach the server.\n\n\
                 (By default, mosh uses a UDP port between 60000 and 61000. The -p option\n\
                 selects a specific UDP port number.)\n",
                self.ip,
                self.port,
                self.port
            );
            if let Some(why) = self.path.last_failure() {
                errp!("\nUsing ssh instead did not work either: {why}\n");
            }
        } else if self.network.is_some() && !self.clean_shutdown && !self.is_detached() {
            errp!(
                "\n\nmosh did not shut down cleanly. Please note that the\n\
                 mosh-server process may still be running on the server.\n"
            );
        }
    }

    /// mosh-rs scrollback: moves the cursor to the start of the first row
    /// below the screen's text, or of the cursor's row if that is lower
    /// (scrolling the host when the text reaches the last row).
    fn cursor_below_screen(&self) -> Vec<u8> {
        let fb = &self.local_framebuffer;
        let below_text = fb
            .get_rows()
            .iter()
            .rposition(|r| r.cells.iter().any(|c| !c.empty()))
            .map_or(0, |r| r as i32 + 1);
        let row = below_text.max(fb.ds.get_cursor_row());
        let height = fb.ds.get_height();
        if row < height {
            format!("\x1b[{};1H", row + 1).into_bytes()
        } else {
            format!("\x1b[{height};1H\r\n").into_bytes()
        }
    }

    /// Returns false where upstream's `main_init` returns early (the window
    /// size cannot be read); upstream then dereferences a null network.
    fn main_init(&mut self) -> Result<bool, Error> {
        self.sel.add_signal(SIGWINCH);
        self.sel.add_signal(SIGTERM);
        self.sel.add_signal(SIGINT);
        self.sel.add_signal(SIGHUP);
        self.sel.add_signal(SIGPIPE);
        self.sel.add_signal(SIGCONT);

        /* get initial window size */
        self.window_size = match tty::window_size() {
            Ok(ws) => ws,
            Err(e) => {
                perror("ioctl TIOCGWINSZ", &e);
                return Ok(false);
            }
        };
        let (ws_col, ws_row) = self.window_size;

        /* local state */
        self.local_framebuffer = Framebuffer::new(i32::from(ws_col), i32::from(ws_row));
        self.new_state = Framebuffer::new(1, 1);

        /* initialize screen */
        let init = self
            .display
            .new_frame(false, &self.local_framebuffer, &self.local_framebuffer);
        swrite_frame(init.as_bytes());

        /* mosh-rs (PLAN.md 13.3): before the server starts the program */
        self.ask_host_terminal();

        /* open network */
        let blank = UserStream::new();
        let mut local_terminal = Complete::new(usize::from(ws_col), usize::from(ws_row));
        if self.scrollback == Scrollback::Pending {
            /* mosh-rs scrollback: every copy of the remote state shares it */
            self.received = Some(local_terminal.enable_scrollback_receive());
        }
        if self.notifier.wanted() {
            self.received_notifications = Some(local_terminal.enable_notifications_receive());
        }
        local_terminal.enable_text_styles();
        let mut network =
            NetworkType::new_client(&blank, &local_terminal, &self.key, &self.ip, &self.port)?;

        network.set_send_delay(1); /* minimal delay on outgoing keystrokes */

        /* mosh-rs (PLAN.md 6.1, 13.3): as the first event */
        self.announced = self.capabilities();
        network
            .get_current_state()
            .push_back_capabilities(self.announced);

        /* tell server the size of the terminal */
        network
            .get_current_state()
            .push_back_resize(Resize::new(usize::from(ws_col), usize::from(ws_row)));

        /* be noisy as necessary */
        network.set_verbose(self.verbose);
        Select::set_verbose(self.verbose);

        self.network = Some(network);
        let typed_early = std::mem::take(&mut self.typed_early);
        Ok(self.process_inputs(&typed_early, false) == Step::Continue)
    }

    /// mosh-rs: what the client supports beyond upstream (PLAN.md 6.1, 13.3).
    fn capabilities(&self) -> ClientCapabilities {
        ClientCapabilities {
            scrollback: self.received.is_some(),
            notifications: self.received_notifications.is_some(),
            keyboard: self.use_keyboard().then(|| self.host_keys.kitty_flags()),
            text_styles: true,
            colors: self.host_keys.colors(),
        }
    }

    /// mosh-rs: `mosh --keyboard=off` was not given (PLAN.md 13.3).
    fn use_keyboard(&self) -> bool {
        std::env::var_os("MOSH_KEYBOARD").is_none_or(|v| v != "off")
    }

    /// mosh-rs (PLAN.md 13.3): asks the host terminal for its keyboard flags
    /// and colours and waits a moment for the answers. What the user types
    /// meanwhile is kept for the session.
    fn ask_host_terminal(&mut self) {
        let term = std::env::var("TERM").unwrap_or_default();
        if !self.use_keyboard() || ["", "dumb", "linux"].contains(&term.as_str()) {
            return;
        }
        swrite(self.host_keys.ask());
        freeze_timestamp();
        let deadline = timestamp() + ANSWER_TIMEOUT;
        while self.host_keys.waiting() && timestamp() < deadline {
            self.sel.clear_fds();
            self.sel.add_fd(tty::stdin_fd());
            // At most ANSWER_TIMEOUT, so the cast is lossless.
            let active_fds = self.sel.select((deadline - timestamp()) as i32);
            freeze_timestamp();
            if self.sel.any_signal() {
                self.sel.keep_signals(); /* for the event loop, now */
                return;
            }
            let mut buf = [0u8; 4096];
            // An error or end of file shows again in the main loop.
            if active_fds.is_err() || !self.sel.read(tty::stdin_fd()) {
                continue;
            }
            let Ok(n @ 1..) = tty::read_stdin(&mut buf) else {
                return;
            };
            let (inputs, question) = self.host_keys.scan(&buf[..n]);
            swrite(question);
            self.typed_early.extend(inputs);
        }
    }

    /// mosh-rs (PLAN.md 13.3): after each frame, sets the keyboard mode the
    /// remote program wants and shows new notifications.
    fn update_host(&mut self) {
        let Some(network) = &self.network else {
            return;
        };
        // While the escape key waits for the next one, keys arrive plainly.
        let wanted = if self.quit_sequence_started || !self.use_keyboard() {
            KeyboardMode::default()
        } else {
            network.get_latest_remote_state().state.keyboard_mode()
        };
        let mut out = self.host_keys.set_mode(wanted);
        if !out.is_empty() {
            self.set_panic_close();
        }
        self.notifier.bell(self.local_framebuffer.get_bell_count());
        if let Some(received) = &self.received_notifications {
            let (missed, notifications) = received.borrow_mut().take();
            out.extend(self.notifier.show(missed, notifications));
        }
        if !out.is_empty() {
            swrite(&out);
        }
        self.notifier.run_commands();
    }

    fn output_new_frame(&mut self) {
        let Some(network) = &self.network else {
            /* clean shutdown even when not initialized */
            return;
        };

        /* mosh-rs scrollback: the first frame tells whether the server keeps
        history. A server frame can predate the capability: when the client's
        first datagrams are lost and its next diff is from a state the server
        never got, the server drops that diff but now knows the client's
        address and sends an empty ack. So a later announcement still turns
        scrollback on (only for a client that asked for it). */
        let mut out = Vec::new();
        if network.get_remote_state_num() != 0 {
            let announced = network.get_latest_remote_state().state.get_scrollback_on();
            match self.scrollback {
                Scrollback::Pending => out = self.decide_scrollback(announced),
                Scrollback::Off if announced && self.received.is_some() => {
                    out = self.decide_scrollback(true)
                }
                _ => {}
            }
        }
        let network = self.network.as_ref().expect("network initialized");

        /* fetch target state */
        self.new_state = network.get_latest_remote_state().state.get_fb().clone();

        /* apply local overlays */
        self.overlays.apply(&mut self.new_state);

        if self.scrollback == Scrollback::On {
            /* mosh-rs scrollback: history lines first, then the frame. The
            host follows the program's screen (PLAN.md 6.6); lines go into
            the host's history only from its main screen: the ones that
            left before the program switched go first, the ones after it
            switched back go after the host restored its main screen, and
            none are written while the host shows its alternate screen. */
            let alternate = self
                .network
                .as_ref()
                .expect("network initialized")
                .get_latest_remote_state()
                .state
                .alternate_screen();
            if alternate && !self.host_alternate {
                out.extend(self.inject_history());
                out.extend(self.host_keys.off()); /* one mode for each screen */
                out.extend_from_slice(b"\x1b[?1049h");
                self.host_alternate = true;
                self.set_panic_close();
                self.repaint_requested = true;
            } else if !alternate && self.host_alternate {
                out.extend(self.host_keys.off());
                out.extend_from_slice(b"\x1b[?1049l");
                self.host_alternate = false;
                self.set_panic_close();
                self.repaint_requested = true;
                out.extend(self.inject_history());
            } else if !self.host_alternate {
                out.extend(self.inject_history());
            }
            // A frame of another size than the host's would wrap and scroll
            // the host; wait for the server to apply the resize. The host
            // may reflow its screen meanwhile, so the next frame repaints.
            let (ws_col, ws_row) = self.window_size;
            if self.new_state.ds.get_width() != i32::from(ws_col)
                || self.new_state.ds.get_height() != i32::from(ws_row)
            {
                swrite_frame(&out);
                self.repaint_requested = true;
                return;
            }
        }

        /* calculate minimal difference from where we are */
        let diff = self.display.new_frame(
            !self.repaint_requested,
            &self.local_framebuffer,
            &self.new_state,
        );
        out.extend_from_slice(diff.as_bytes());
        swrite_frame(&out);

        self.repaint_requested = false;

        // `local_framebuffer = new_state`; new_state is replaced before its next use.
        std::mem::swap(&mut self.local_framebuffer, &mut self.new_state);
        if self.local_framebuffer.ds.cursor_shape != self.new_state.ds.cursor_shape {
            self.set_panic_close();
        }
    }

    fn process_network_input(&mut self) -> Result<(), Error> {
        let network = self.network.as_mut().expect("network initialized");
        network.recv()?;
        /* mosh-rs scrollback: the server waits for this ack to send more history */
        if self
            .received
            .as_ref()
            .is_some_and(|r| r.borrow().has_pending())
        {
            network.send_now();
        }

        /* Now give hints to the overlays */
        let notifications = self.overlays.get_notification_engine();
        notifications.server_heard(network.get_latest_remote_state().timestamp);
        notifications.server_acked(network.get_sent_state_acked_timestamp());

        let predictions = self.overlays.get_prediction_engine();
        predictions.set_local_frame_acked(network.get_sent_state_acked());
        predictions.set_send_interval(network.send_interval());
        predictions
            .set_local_frame_late_acked(network.get_latest_remote_state().state.get_echo_ack());
        Ok(())
    }

    /// mosh-rs: the host to name when contact is lost.
    pub fn set_server_name(&mut self, host: &str) {
        self.overlays
            .get_notification_engine()
            .set_server_name(host);
    }

    fn net(&mut self) -> &mut NetworkType {
        self.network.as_mut().expect("network initialized")
    }

    fn process_user_input(&mut self) -> Step {
        const BUF_SIZE: usize = 16384;
        let mut buf = [0u8; BUF_SIZE];

        /* fill buffer if possible */
        let bytes_read = match tty::read_stdin(&mut buf) {
            Ok(0) => return self.input_ended(), /* EOF */
            Ok(n) => n,
            Err(e) => {
                perror("read", &e);
                return self.input_ended();
            }
        };

        if !matches!(self.state, ClientState::Running) {
            return Step::Continue; /* leaving: input is dropped */
        }
        let sent_state_last = self.net().get_sent_state_last();
        self.overlays
            .get_prediction_engine()
            .set_local_frame_sent(sent_state_last);

        /* Don't predict for bulk data. */
        let paste = bytes_read > 100;
        if paste {
            self.overlays.get_prediction_engine().reset();
        }

        let (inputs, question) = self.host_keys.scan(&buf[..bytes_read]);
        if !question.is_empty() {
            swrite(question);
        }
        let capabilities = self.capabilities();
        if capabilities != self.announced {
            /* mosh-rs: an answer from the host terminal that came late */
            self.announced = capabilities;
            self.net()
                .get_current_state()
                .push_back_capabilities(capabilities);
        }
        self.process_inputs(&inputs, paste)
    }

    fn process_inputs(&mut self, inputs: &[Input], paste: bool) -> Step {
        if !inputs.is_empty() {
            self.net().key_pressed();
        }
        for input in inputs {
            let step = self.process_input(input, paste);
            if step != Step::Continue {
                return step;
            }
        }
        Step::Continue
    }

    /// The body of upstream's loop over the bytes read, for one byte or
    /// (mosh-rs, PLAN.md 13.3) one key that arrived as an escape sequence.
    fn process_input(&mut self, input: &Input, paste: bool) -> Step {
        if self.state != ClientState::Running {
            return Step::Continue; /* leaving: input is dropped */
        }
        // `byte` is what upstream's code compares: the typed byte, or the one
        // the key would have been. -1 is no byte.
        let (byte, sent, predict) = match input {
            Input::Byte(b) => (
                i32::from(*b),
                std::slice::from_ref(b),
                std::slice::from_ref(b),
            ),
            Input::Key(k) => (k.plain.map_or(-1, i32::from), &k.bytes[..], &k.predict[..]),
        };
        if !paste {
            for &the_byte in predict {
                self.overlays
                    .get_prediction_engine()
                    .new_user_byte(the_byte, &self.local_framebuffer);
            }
        }

        /* mosh-rs: key releases and modifier keys start and end nothing */
        if let Input::Key(Key {
            kind: KeyKind::Release | KeyKind::Modifier,
            ..
        }) = input
        {
            if byte != self.escape_key {
                self.push_back_userbytes(sent);
            }
            return Step::Continue;
        }

        if self.quit_sequence_started {
            if byte == i32::from(b'.') {
                /* Quit sequence is Ctrl-^ . */
                return self.end("Exiting on user request...");
            } else if byte == 0x1a {
                /* Suspend sequence is escape_key Ctrl-Z */
                /* Restore terminal and terminal-driver state */
                let mut out = self.close();
                if self.scrollback == Scrollback::On {
                    // mosh-rs scrollback: the screen is mosh's, not
                    // history; the local shell gets an empty main
                    // screen (the next frame re-enters the alternate
                    // screen if the program is still in it).
                    if self.host_alternate {
                        out.extend_from_slice(b"\x1b[?1049l");
                        self.host_alternate = false;
                        self.set_panic_close();
                    }
                    out.extend_from_slice(ERASE_SCREEN_KEEP_HISTORY);
                    self.screen_given_away = true;
                }
                swrite(&out);

                if let Err(e) = with_guard(|g| g.restore_saved()) {
                    perror("tcsetattr", &e);
                    std::process::exit(1);
                }

                outp!("\n\x1b[37;44m[mosh is suspended.]\x1b[m\n");

                let _ = std::io::stdout().flush();
                let _ = std::io::stderr().flush();

                /* actually suspend */
                tty::suspend_self();

                if !self.resume() {
                    return self.input_ended();
                }
            } else if (byte == self.escape_pass_key) || (byte == self.escape_pass_key2) {
                /* Emulation sequence to type escape_key is escape_key +
                escape_pass_key (that is escape key without Ctrl) */
                let escape_key = std::mem::take(&mut self.escape_bytes);
                self.push_back_userbytes(&escape_key);
            } else if byte == i32::from(b'd') {
                /* mosh-rs (PLAN.md 13.1): leave, the session goes on */
                if self.detach_key() {
                    return Step::Continue;
                }
            } else {
                /* Escape key followed by anything other than . and ^ gets sent literally */
                let escape_key = std::mem::take(&mut self.escape_bytes);
                self.push_back_userbytes(&escape_key);
                self.push_back_userbytes(sent);
            }

            self.quit_sequence_started = false;

            let help = self.escape_help();
            if self
                .overlays
                .get_notification_engine()
                .get_notification_string()
                == help
            {
                self.overlays
                    .get_notification_engine()
                    .set_notification_string("", false, true);
            }

            return Step::Continue;
        }

        self.quit_sequence_started = (self.escape_key > 0)
            && (byte == self.escape_key)
            && (self.lf_entered || (!self.escape_requires_lf));
        if self.quit_sequence_started {
            self.lf_entered = false;
            let help = self.escape_help();
            self.overlays
                .get_notification_engine()
                .set_notification_string(&help, true, false);
            self.escape_bytes = sent.to_vec();
            return Step::Continue;
        }

        /* LineFeed, Ctrl-J, '\n' or CarriageReturn, Ctrl-M, '\r' */
        self.lf_entered = (byte == 0x0A) || (byte == 0x0D);

        if byte == 0x0C {
            /* Ctrl-L */
            self.repaint_requested = true;
        }

        self.push_back_userbytes(sent);

        Step::Continue
    }

    fn push_back_userbytes(&mut self, bytes: &[u8]) {
        let state = self.net().get_current_state();
        for &b in bytes {
            state.push_back_userbyte(UserByte::new(b));
        }
    }

    fn process_resize(&mut self) -> bool {
        /* get new size */
        self.window_size = match tty::window_size() {
            Ok(ws) => ws,
            Err(e) => {
                perror("ioctl TIOCGWINSZ", &e);
                return false;
            }
        };

        /* tell remote emulator */
        let (ws_col, ws_row) = self.window_size;
        let res = Resize::new(usize::from(ws_col), usize::from(ws_row));

        if self.state == ClientState::Running {
            self.net().get_current_state().push_back_resize(res);
        }

        /* note remote emulator will probably reply with its own Resize to adjust our state */

        /* tell prediction engine */
        self.overlays.get_prediction_engine().reset();

        true
    }

    /// The event loop. Ok(true) after a clean shutdown; Err for what
    /// upstream throws out of `main` (network setup errors, fatal crypto errors).
    pub fn main(&mut self) -> Result<bool, Error> {
        /* initialize signal handling and structures */
        if !self.main_init()? {
            return Ok(false);
        }

        loop {
            match self.main_loop_body() {
                Ok(Step::Continue) => {}
                Ok(Step::Break) => break,
                Ok(Step::ReturnFalse) => return Ok(false),
                Err(Error::Network(e)) => {
                    if !self.net().shutdown_in_progress() {
                        self.overlays
                            .get_notification_engine()
                            .set_network_error(&e.to_string());
                    }

                    std::thread::sleep(std::time::Duration::from_millis(200)); /* 0.2 sec */
                    freeze_timestamp();
                }
                Err(Error::Crypto(e)) => {
                    if e.fatal {
                        return Err(Error::Crypto(e));
                    }
                    let tmp = swprintf128(format!("Crypto exception: {e}"));
                    self.overlays
                        .get_notification_engine()
                        .set_notification_string(&tmp, false, true);
                }
            }
        }
        Ok(self.clean_shutdown || self.is_detached())
    }

    /// One pass of upstream's `while ( 1 ) { try { ... } }`.
    fn main_loop_body(&mut self) -> Result<Step, Error> {
        self.output_new_frame();
        self.update_host();

        let mut wait_time = self.net().wait_time().min(self.overlays.wait_time());
        wait_time = wait_time
            .min(self.host_keys.wait_time())
            .min(self.notifier.wait_time());

        /* mosh-rs (PLAN.md 13.1): leaving while the session goes on */
        match self.detach_wait() {
            Some(0) => return Ok(Step::Break),
            Some(left) => wait_time = wait_time.min(left),
            None => {}
        }

        /* mosh-rs: a notice expires */
        if let Some((_, until)) = self.notice {
            let now = timestamp();
            if now >= until {
                self.clear_notice();
            } else {
                wait_time = wait_time.min(i32::try_from(until - now).unwrap_or(i32::MAX));
            }
        }

        /* Handle startup "Connecting..." message */
        if self.still_connecting() {
            wait_time = wait_time.min(250);
        }

        if let Some(network) = &mut self.network {
            wait_time = wait_time.min(self.path.wait_time(network)); /* mosh-rs relay */
        }

        /* poll for events */
        /* network->fd() can in theory change over time */
        self.sel.clear_fds();
        let fd_list = self.net().fds();
        for &fd in fd_list.iter() {
            self.sel.add_fd(fd);
        }
        if self.terminal_open {
            self.sel.add_fd(tty::stdin_fd());
        }

        let active_fds = self.sel.select(wait_time);
        // Upstream's Select::select freezes the clock before returning.
        freeze_timestamp();
        if let Err(e) = active_fds {
            perror("select", &e);
            return Ok(Step::Break);
        }

        let mut network_ready_to_read = false;

        for &fd in fd_list.iter() {
            if self.sel.read(fd) {
                /* packet received from the network */
                /* we only read one socket each run */
                network_ready_to_read = true;
            }
        }

        /* mosh-rs relay: anything else that is readable still is next time */
        if network_ready_to_read && !self.path.take_wakeup() {
            self.process_network_input()?;
        }

        if self.terminal_open && self.sel.read(tty::stdin_fd()) {
            /* input from the user needs to be fed to the network */
            if let Step::Break = self.process_user_input() {
                return Ok(Step::Break);
            }
        }

        /* mosh-rs: a key sequence that did not go on */
        let held = self.host_keys.flush();
        match self.process_inputs(&held, false) {
            Step::Continue => {}
            step => return Ok(step),
        }

        if self.sel.signal(SIGWINCH) && !self.process_resize() {
            /* resize */
            return Ok(Step::ReturnFalse);
        }

        if self.sel.signal(SIGCONT) && self.terminal_open && !self.resume() {
            if let Step::Break = self.input_ended() {
                return Ok(Step::Break);
            }
        }

        // Upstream's `||` stops at the first signal it consumes; so does this.
        if self.sel.signal(SIGTERM) || self.sel.signal(SIGHUP) || self.sel.signal(SIGPIPE) {
            /* mosh-rs (PLAN.md 13.1): the terminal or the computer goes away */
            if let Step::Break = self.put_away("Signal received, shutting down...") {
                return Ok(Step::Break);
            }
        } else if self.sel.signal(SIGINT) {
            /* shutdown signal */
            if let Step::Break = self.end("Signal received, shutting down...") {
                return Ok(Step::Break);
            }
        }

        /* quit if our shutdown has been acknowledged */
        if self.net().shutdown_in_progress() && self.net().shutdown_acknowledged() {
            self.clean_shutdown = true;
            return Ok(Step::Break);
        }

        /* quit after shutdown acknowledgement timeout */
        if self.net().shutdown_in_progress() && self.net().shutdown_ack_timed_out() {
            return Ok(Step::Break);
        }

        /* quit if we received and acknowledged a shutdown request */
        if self.net().counterparty_shutdown_ack_sent() {
            self.clean_shutdown = true;
            return Ok(Step::Break);
        }

        /* write diagnostic message if can't reach server */
        let since_remote_state =
            timestamp().wrapping_sub(self.net().get_latest_remote_state().timestamp);
        if self.still_connecting()
            && (!self.net().shutdown_in_progress())
            && (since_remote_state > 250)
        {
            /* mosh-rs relay: a new ssh login can take longer than 15 s */
            let limit = if self.path.is_starting_relay() {
                40000
            } else {
                15000
            };
            if since_remote_state > limit {
                if let Step::Break = self.end("Timed out waiting for server...") {
                    return Ok(Step::Break);
                }
            } else if self.notice.is_none() {
                let tmp = self
                    .path
                    .connecting_message(&self.port)
                    .map_or_else(|| self.connecting_notification.clone(), swprintf128);
                self.connecting_shown = tmp.clone();
                self.overlays
                    .get_notification_engine()
                    .set_notification_string(&tmp, false, true);
            }
        } else if (self.net().get_remote_state_num() != 0)
            && (self
                .overlays
                .get_notification_engine()
                .get_notification_string()
                == self.connecting_shown)
        {
            self.overlays
                .get_notification_engine()
                .set_notification_string("", false, true);
        }

        /* mosh-rs relay (PLAN.md 13.2) */
        let (ws_col, ws_row) = self.window_size;
        let size = Resize::new(usize::from(ws_col), usize::from(ws_row));
        let network = self.network.as_mut().expect("network initialized");
        if let Some(notice) = self.path.step(network, size) {
            self.show_path(&notice);
        }
        self.show_relay_notice();

        self.net().tick()?;

        let send_error = self.net().get_send_error();
        if !send_error.is_empty() {
            let e = std::mem::take(send_error);
            self.overlays
                .get_notification_engine()
                .set_network_error(&e);
        } else {
            self.overlays
                .get_notification_engine()
                .clear_network_error();
        }

        Ok(Step::Continue)
    }
}
