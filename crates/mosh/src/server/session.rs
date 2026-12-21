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

//! The life of a session across clients (PLAN.md 13.1): its state, its
//! control socket, and the endpoints besides the current client's.
//!
//! `serve` owns the current endpoint (`network`). This module hands out a
//! new endpoint when `mosh-server attach` asks for one, tells `serve` when
//! the new client has spoken (then `serve` swaps the two), and sees the old
//! client off. An endpoint is a `Transport` with its own socket and key.

use mosh_network::{timestamp, Error};
use mosh_platform::control::{ControlSocket, SocketDir};
use mosh_platform::errln;
use mosh_platform::select::Select;
use std::io::{self, Write};

use super::ServerConnection;
use crate::printable;
use crate::statesync::{Complete, UserStream};

/// How long a client must be silent to count as detached (upstream's limit
/// for the "via mosh" utmp record).
const DETACHED_AFTER: u64 = 30_000;
/// How long a new endpoint waits for its client (upstream's limit for a new
/// session's first client).
const OFFER_LIFETIME: u64 = 60_000;
/// How long an ended session waits for a client that was just told to
/// connect (upstream's limit for a shutdown acknowledgement).
const LATE_CLIENT: u64 = 10_000;
/// Replaced endpoints kept until their client has heard that it was
/// replaced; the oldest goes first.
const MAX_REPLACED: usize = 4;
/// Longest title, program name and notification in an answer to `list`, in
/// characters.
const MAX_TEXT: usize = 200;

/// What is known of the current client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contact {
    /// The session is new and no client has spoken yet.
    NotYet,
    /// Heard from within `DETACHED_AFTER`.
    Attached,
    /// Silent for longer.
    Detached,
}

/// An endpoint handed out by `attach` whose client has not spoken yet.
pub struct Offer {
    endpoint: ServerConnection,
    made: u64,
}

/// Every state a session can be in; PLAN.md 13.1 has the transitions.
enum SessionState {
    Serving(Contact),
    /// The old client is served until the offer is used.
    Replacing(Contact, Offer),
    /// Over. Holds the endpoint of a client that was told to connect just
    /// before the end, so that it can be told.
    Ended(Option<ServerConnection>),
}

impl SessionState {
    fn name(&self) -> &'static str {
        match self {
            SessionState::Serving(Contact::NotYet) => "starting",
            SessionState::Serving(Contact::Attached) => "attached",
            SessionState::Serving(Contact::Detached) => "detached",
            SessionState::Replacing(..) => "attaching",
            SessionState::Ended(_) => "ended",
        }
    }
}

/// The session of this process.
pub struct Session {
    state: SessionState,
    control: Option<ControlSocket>,
    /// Endpoints of clients that were replaced and may not know it yet.
    replaced: Vec<ServerConnection>,
    /// The program, shown by `ls` until it sets a title.
    command: String,
    started: u64,
    /// When the user last typed, or attached.
    typed: u64,
    /// When the program last wrote or the user last typed.
    active: u64,
}

/// Sends what is due on a closing endpoint and reads its client's answer;
/// returns whether it is finished. The input it carries is never looked at.
fn see_off(endpoint: &mut ServerConnection, sel: &Select) -> bool {
    let heard = endpoint.fds().iter().any(|&fd| sel.read(fd)) && endpoint.recv().is_ok();
    // Once upstream's limit for an answer has passed, only a client that
    // speaks again (a laptop that wakes up) is worth a packet.
    if heard || !endpoint.shutdown_ack_timed_out() {
        let _ = endpoint.tick();
    }
    endpoint.shutdown_acknowledged() || endpoint.counterparty_shutdown_ack_sent()
}

fn wait_time(endpoint: &mut ServerConnection) -> i32 {
    if endpoint.shutdown_ack_timed_out() {
        i32::MAX
    } else {
        endpoint.wait_time()
    }
}

impl Session {
    /// A new session running `command`, listed under the lowest free number.
    /// If it cannot be listed it says so and runs all the same.
    pub fn new(command: &str) -> Session {
        let control = SocketDir::open(true)
            .and_then(|dir| dir.expect("open creates it").register())
            .map_err(|e| {
                errln!("mosh-server: this session cannot be listed or attached to: {e}");
            })
            .ok();
        let now = timestamp();
        Session {
            state: SessionState::Serving(Contact::NotYet),
            control,
            replaced: Vec::new(),
            command: printable(command).chars().take(MAX_TEXT).collect(),
            started: now,
            typed: now,
            active: now,
        }
    }

    /// Every transition goes through here; returns the state left.
    fn change(&mut self, state: SessionState) -> SessionState {
        errln!("Session {} -> {}.", self.state.name(), state.name());
        std::mem::replace(&mut self.state, state)
    }

    /// Transition: what the current client's silence means. `silent` is how
    /// long ago it was heard, `None` if no client has ever been.
    pub fn observe_client(&mut self, silent: Option<u64>) {
        let contact = match silent {
            None => Contact::NotYet,
            Some(ms) if ms > DETACHED_AFTER => Contact::Detached,
            Some(_) => Contact::Attached,
        };
        match &mut self.state {
            SessionState::Serving(old) if *old != contact => {
                self.change(SessionState::Serving(contact));
            }
            SessionState::Replacing(old, _) => *old = contact,
            _ => {}
        }
    }

    /// Transition: a new endpoint was handed out. An unused older one is
    /// closed, and its client told.
    fn offer(&mut self, endpoint: ServerConnection) {
        let contact = match &self.state {
            SessionState::Serving(contact) | SessionState::Replacing(contact, _) => *contact,
            SessionState::Ended(_) => return, /* has no control socket, so never asked */
        };
        let offer = Offer {
            endpoint,
            made: timestamp(),
        };
        if let SessionState::Replacing(_, older) =
            self.change(SessionState::Replacing(contact, offer))
        {
            self.replace(older.endpoint);
        }
    }

    /// Transition: nobody used the offer in time.
    fn withdraw_offer(&mut self) {
        if let SessionState::Replacing(contact, _) = self.state {
            self.change(SessionState::Serving(contact));
        }
    }

    /// Transition: the offer's client has spoken. Returns its endpoint.
    fn take_over(&mut self) -> Option<ServerConnection> {
        if !matches!(self.state, SessionState::Replacing(..)) {
            return None;
        }
        self.typed = timestamp();
        match self.change(SessionState::Serving(Contact::Attached)) {
            SessionState::Replacing(_, offer) => Some(offer.endpoint),
            _ => None,
        }
    }

    /// Transition: the program ended, or the server was told to stop.
    pub fn end(&mut self, terminal: &Complete) {
        if matches!(self.state, SessionState::Ended(_)) {
            return;
        }
        if let Some(control) = self.control.take() {
            control.remove();
        }
        if let SessionState::Replacing(_, offer) = self.change(SessionState::Ended(None)) {
            let mut late = offer.endpoint;
            late.set_current_state(terminal);
            late.start_shutdown();
            self.state = SessionState::Ended(Some(late));
        }
    }

    /// Tells the client of `endpoint` that the session goes on elsewhere.
    pub fn replace(&mut self, mut endpoint: ServerConnection) {
        if endpoint.shutdown_in_progress() {
            return;
        }
        let mut last = endpoint.get_current_state().clone();
        last.set_opened_elsewhere();
        endpoint.set_current_state(&last);
        endpoint.start_shutdown();
        if self.replaced.len() == MAX_REPLACED {
            self.replaced.remove(0);
        }
        self.replaced.push(endpoint);
    }

    /// The user typed.
    pub fn note_typed(&mut self) {
        self.typed = timestamp();
        self.active = self.typed;
    }

    /// The program wrote.
    pub fn note_output(&mut self) {
        self.active = timestamp();
    }

    /// Whether no client has been heard and none is on its way: upstream's
    /// 60 s limit for a new session applies.
    pub fn waits_for_first_client(&self) -> bool {
        matches!(self.state, SessionState::Serving(Contact::NotYet))
    }

    /// Descriptors to poll besides the current endpoint's.
    pub fn add_fds(&self, sel: &mut Select) {
        if let Some(control) = &self.control {
            sel.add_fd(control.fd());
        }
        let waiting = match &self.state {
            SessionState::Replacing(_, offer) => Some(&offer.endpoint),
            SessionState::Ended(late) => late.as_ref(),
            SessionState::Serving(_) => None,
        };
        for endpoint in self.replaced.iter().chain(waiting) {
            for fd in endpoint.fds() {
                sel.add_fd(fd);
            }
        }
    }

    /// Milliseconds until something here is due.
    pub fn wait_time(&mut self) -> i32 {
        let state = match &mut self.state {
            SessionState::Serving(_) | SessionState::Ended(None) => i32::MAX,
            SessionState::Replacing(_, offer) => {
                // at most OFFER_LIFETIME, so the cast is exact
                (offer.made + OFFER_LIFETIME).saturating_sub(timestamp()) as i32
            }
            SessionState::Ended(Some(late)) => wait_time(late),
        };
        self.replaced
            .iter_mut()
            .map(wait_time)
            .fold(state, i32::min)
    }

    /// After a `select` on `add_fds`: answers requests and moves the other
    /// endpoints along. Returns the endpoint of a new client that has just
    /// spoken; its first state has been received.
    pub fn handle_events(
        &mut self,
        sel: &Select,
        terminal: &Complete,
        verbose: u32,
    ) -> Option<ServerConnection> {
        self.replaced.retain_mut(|e| !see_off(e, sel));

        let spoken = match &mut self.state {
            SessionState::Replacing(_, offer) => {
                let readable = offer.endpoint.fds().iter().any(|&fd| sel.read(fd));
                if readable {
                    if let Err(Error::Network(e)) = offer.endpoint.recv() {
                        errln!("{e}");
                    }
                }
                if offer.endpoint.get_remote_state_num() != 0 {
                    self.take_over()
                } else {
                    if timestamp() >= offer.made + OFFER_LIFETIME {
                        self.withdraw_offer();
                    }
                    None
                }
            }
            SessionState::Ended(late) => {
                if late.as_mut().is_some_and(|e| see_off(e, sel)) {
                    *late = None;
                }
                None
            }
            SessionState::Serving(_) => None,
        };

        if self.control.as_ref().is_some_and(|c| sel.read(c.fd())) {
            if let Err(e) = self.answer_request(terminal, verbose) {
                errln!("Control socket: {e}");
            }
        }
        spoken
    }

    fn answer_request(&mut self, terminal: &Complete, verbose: u32) -> io::Result<()> {
        let Some(control) = &self.control else {
            return Ok(());
        };
        let Some((mut stream, line)) = control.accept()? else {
            return Ok(());
        };
        let words: Vec<&str> = line.split(' ').collect();
        let answer = match words[..] {
            ["list"] => self.describe(terminal),
            ["attach", ip, ports] => {
                let ip = Some(ip).filter(|v| *v != "-");
                let ports = Some(ports).filter(|v| *v != "-");
                match self.make_endpoint(ip, ports, verbose) {
                    Ok(endpoint) => match endpoint.port() {
                        Ok(port) => {
                            let answer = format!("ok\nport={port}\nkey={}\n", endpoint.get_key());
                            self.offer(endpoint);
                            answer
                        }
                        Err(e) => format!("error {e}\n"),
                    },
                    Err(Error::Network(e)) => format!("error {e}\n"),
                    Err(Error::Crypto(e)) => format!("error {e}\n"),
                }
            }
            _ => "error this session does not know that request\n".to_string(),
        };
        stream.write_all(answer.as_bytes())
    }

    /// A new endpoint, whose state 0 is a 1x1 screen: the first frame then
    /// always holds the size and a full repaint, whatever the client's size.
    fn make_endpoint(
        &mut self,
        ip: Option<&str>,
        ports: Option<&str>,
        verbose: u32,
    ) -> Result<ServerConnection, Error> {
        let make =
            || ServerConnection::new_server(&Complete::new(1, 1), &UserStream::new(), ip, ports);
        let mut endpoint = match make() {
            // The wanted port may be held for a replaced client.
            Err(_) if !self.replaced.is_empty() => {
                self.replaced.clear();
                make()?
            }
            made => made?,
        };
        endpoint.set_verbose(verbose);
        Ok(endpoint)
    }

    /// The answer to `list`.
    fn describe(&self, terminal: &Complete) -> String {
        let now = timestamp();
        let fb = terminal.get_fb();
        let title: String = fb
            .get_window_title()
            .iter()
            .filter_map(|&c| char::from_u32(c))
            .take(MAX_TEXT)
            .collect();
        let mut answer = format!(
            "ok\nstate={}\nsize={}x{}\nstarted={}\ntyped={}\nactive={}\ntitle={}\ncommand={}\n",
            self.state.name(),
            fb.ds.get_width(),
            fb.ds.get_height(),
            now.saturating_sub(self.started),
            now.saturating_sub(self.typed),
            now.saturating_sub(self.active),
            printable(&title),
            self.command,
        );
        if let Some(text) = waiting_for_you(terminal) {
            let text: String = printable(&text).chars().take(MAX_TEXT).collect();
            answer += &format!("waiting={text}\n");
        }
        answer
    }

    /// Gives a client that was told to connect just before the end the time
    /// to do so and to hear that the session is over.
    pub fn linger(&mut self, terminal: &Complete) {
        let end = timestamp() + LATE_CLIENT;
        let mut sel = Select::new();
        while matches!(self.state, SessionState::Ended(Some(_))) && timestamp() < end {
            sel.clear_fds();
            self.add_fds(&mut sel);
            // both at most LATE_CLIENT ahead
            let left = (end - timestamp()) as i32;
            let ready = sel.select(self.wait_time().min(left));
            mosh_network::freeze_timestamp();
            if ready.is_err() || sel.any_signal() {
                return;
            }
            self.handle_events(&sel, terminal, 0);
        }
    }
}

/// INTEGRATION POINT for notifications (worker TERM, PLAN.md 13.3): the text
/// of the newest notification the user has not seen, for the `WAITING FOR
/// YOU` line that `mosh-server ls` prints below a session. `ls` and the
/// request already carry it; only this function has to be filled in.
fn waiting_for_you(_terminal: &Complete) -> Option<String> {
    None
}
