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

//! How the client leaves a session (PLAN.md 13.1). It ends the session with
//! upstream's shutdown, or detaches: it tells the server that it leaves and
//! the session goes on. It detaches only from a server that announced a
//! session number; anywhere else nobody could ever come back.

use mosh_network::timestamp;

use super::{STMClient, Step};
use crate::printable;

/// How long a detaching client waits for the server to acknowledge the last
/// input. Below the 5 seconds Windows gives a program whose window closes.
const DETACH_WAIT: u64 = 3000;

const NOT_CONNECTED: &str = "Cannot detach: not connected yet.";
const NOT_SUPPORTED: &str = "Cannot detach: this server has no way back to a session.";

/// Every state of the client. Each change goes through `STMClient::change`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClientState {
    /// In use.
    Running,
    /// Upstream's shutdown is in progress: the session ends with the client.
    Ending,
    /// The server is being told that the client leaves, until this time.
    Detaching {
        /// When to go without an acknowledgement.
        until: u64,
    },
    /// Left; the session goes on.
    Detached {
        /// The server acknowledged everything that was typed.
        acknowledged: bool,
    },
}

impl STMClient {
    fn change(&mut self, state: ClientState) {
        self.state = state;
    }

    /// The number the server announced for `mosh --attach`. `None` for a
    /// server without that, and while it is not known yet.
    fn session_id(&self) -> Option<u32> {
        let network = self.network.as_ref()?;
        network.get_latest_remote_state().state.get_session_id()
    }

    /// Whether this client was to attach to a running session and has not seen
    /// it. It then goes without a word: the session is not its to end.
    fn never_attached(&self) -> bool {
        self.still_connecting() && std::env::var_os("MOSH_ATTACHING").is_some_and(|v| v == "1")
    }

    /// Transition Running -> Ending: the session ends. `Step::Break` if
    /// there is nobody to tell.
    pub(super) fn end(&mut self, message: &str) -> Step {
        if !self.net().has_remote_addr() || self.never_attached() {
            return Step::Break;
        }
        if self.state == ClientState::Running {
            if self.session_id().is_some() {
                // The server ends the session only for a client that has
                // acknowledged a screen before it says goodbye.
                self.net().send_now();
                let _ = self.net().tick();
            }
            self.overlays
                .get_notification_engine()
                .set_notification_string(message, true, true);
            self.net().start_shutdown();
            self.change(ClientState::Ending);
        }
        Step::Continue
    }

    /// Transition Running -> Detaching. The caller has checked `session_id`.
    fn detach(&mut self) {
        self.overlays
            .get_notification_engine()
            .set_notification_string("Detaching...", true, false);
        self.net().get_current_state().push_back_detach();
        self.change(ClientState::Detaching {
            until: timestamp() + DETACH_WAIT,
        });
    }

    /// Transition Detaching -> Detached, once the server has everything or
    /// the time is up. Returns the milliseconds left to wait, 0 when done;
    /// `None` if the client is not detaching.
    pub(super) fn detach_wait(&mut self) -> Option<i32> {
        let ClientState::Detaching { until } = self.state else {
            return None;
        };
        let acknowledged = self.net().current_state_acknowledged();
        // at most DETACH_WAIT
        let left = until.saturating_sub(timestamp()) as i32;
        if acknowledged || left == 0 {
            self.change(ClientState::Detached { acknowledged });
            return Some(0);
        }
        Some(left)
    }

    /// The window was closed, or this process is told to go (the computer
    /// shuts down): the session is kept if there is a way back to it, and
    /// ends as upstream if not.
    pub(super) fn put_away(&mut self, message: &str) -> Step {
        if self.state == ClientState::Running && self.session_id().is_some() {
            self.detach();
            return Step::Continue;
        }
        self.end(message)
    }

    /// The local terminal cannot be read any more: its window was closed.
    pub(super) fn input_ended(&mut self) -> Step {
        self.terminal_open = false;
        self.put_away("Exiting...")
    }

    /// `Ctrl-^ d`; returns whether the client detaches.
    pub(super) fn detach_key(&mut self) -> bool {
        if self.session_id().is_some() {
            self.detach();
            return true;
        }
        self.show_notice(if self.still_connecting() {
            NOT_CONNECTED
        } else {
            NOT_SUPPORTED
        });
        false
    }

    /// What the escape key shows: upstream's text, or with the detach key
    /// where it works.
    pub(super) fn escape_help(&self) -> String {
        if self.session_id().is_none() {
            return self.escape_key_help.clone();
        }
        // Both are ASCII characters whenever there is an escape key.
        let pass = char::from(self.escape_pass_key as u8);
        let key = if self.escape_key < 32 {
            format!("Ctrl-{pass}")
        } else {
            format!("\"{pass}\"")
        };
        let detach = if [self.escape_pass_key, self.escape_pass_key2].contains(&i32::from(b'd')) {
            ""
        } else {
            "\"d\" detaches, "
        };
        // With "mosh: " in front this fits in 80 columns.
        format!("Ctrl-Z suspends, {detach}\".\" ends the session, \"{pass}\" types {key}")
    }

    /// Whether the client left a session that goes on.
    pub(super) fn is_detached(&self) -> bool {
        matches!(self.state, ClientState::Detached { .. })
    }

    /// The last lines, printed on the user's own screen.
    pub fn farewell(&self) -> String {
        const EXITING: &str = "[mosh is exiting.]";
        if self.never_attached() {
            return format!("mosh: Not attached. The session was left as it is.\n{EXITING}");
        }
        // `mosh` puts the command together, with the options it was given.
        let command = std::env::var("MOSH_ATTACH_COMMAND")
            .map_or("mosh --attach HOST".to_string(), |c| printable(&c));
        let opened_elsewhere = self
            .network
            .as_ref()
            .is_some_and(|n| n.get_latest_remote_state().state.get_opened_elsewhere());
        let Some(id) = self.session_id() else {
            return match self.state {
                _ if opened_elsewhere => {
                    format!("[mosh: now open in another terminal.]\n{EXITING}")
                }
                // It had a number when this client began to leave.
                ClientState::Detached { .. } => {
                    "[mosh is detached.] The session still runs, but the server cannot make a \
                     socket for coming back to it."
                        .to_string()
                }
                _ => EXITING.to_string(),
            };
        };
        match self.state {
            ClientState::Detached { acknowledged } => {
                let missing = if acknowledged {
                    ""
                } else {
                    "mosh: The server did not answer; what you typed last may not have arrived.\n"
                };
                format!("{missing}[mosh is detached.] To come back: {command} {id}")
            }
            _ if opened_elsewhere => format!(
                "[mosh: now open in another terminal.] To bring it back: {command} {id}\n{EXITING}"
            ),
            // The server never heard that the session should end.
            _ if !self.clean_shutdown => {
                format!("mosh: If the session still runs: {command} {id}\n{EXITING}")
            }
            _ => EXITING.to_string(),
        }
    }
}
