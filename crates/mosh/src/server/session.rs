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
//! the new client has the screen (then `serve` swaps the two), and sees the
//! old client off. An endpoint is a `Transport` with its own key and, unless
//! `-p` leaves only one port, its own port.

use mosh_network::{timestamp, Datagram, Error};
use mosh_platform::control::{ControlSocket, SocketDir};
use mosh_platform::errln;
use mosh_platform::select::Select;
use std::io::{self, Write};
use std::net::SocketAddr;

use super::ServerConnection;
use crate::printable;
use crate::statesync::{Complete, UnacknowledgedKind, UserStream};

/// How long a client must be silent to count as detached (upstream's limit
/// for the "via mosh" utmp record).
const DETACHED_AFTER: u64 = 30_000;
/// How long a new endpoint waits for its client (upstream's limit for a new
/// session's first client).
const OFFER_LIFETIME: u64 = 60_000;
/// How long a client that has not acknowledged the screen may be silent. One
/// that is there sends something every 3 seconds.
const SHOWING_SILENCE: u64 = 15_000;
/// How long an ended session waits for a client that was just told to
/// connect (upstream's limit for a shutdown acknowledgement).
const LATE_CLIENT: u64 = 10_000;
/// Endpoints of clients that are to leave, kept until they have heard it; the
/// oldest goes first.
const MAX_LEAVING: usize = 4;
/// How often a session looks whether its control socket is still there.
const SOCKET_CHECK: u64 = 60_000;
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
    /// Will not be heard again: it said that it leaves.
    Gone,
}

/// How far the client of an offer has come. It gets the session only when it
/// provably has the screen: until then it may be closed, or give up, because
/// nothing reaches it, and both must leave the session as it was.
enum OfferStage {
    /// It has not spoken yet.
    Waiting,
    /// It has spoken and is sent the screen, but has not acknowledged it.
    Showing,
}

/// An endpoint handed out by `attach` whose client does not have the session
/// yet.
struct Offer {
    endpoint: ServerConnection,
    stage: OfferStage,
    made: u64,
}

impl Offer {
    /// Milliseconds until it is given up. What was received is looked at
    /// after every `select`, so that needs no time here.
    fn time_left(&self) -> u64 {
        let end = match self.stage {
            OfferStage::Waiting => self.made + OFFER_LIFETIME,
            OfferStage::Showing => {
                self.endpoint.get_latest_remote_state().timestamp + SHOWING_SILENCE
            }
        };
        end.saturating_sub(timestamp())
    }
}

/// What an offer's client has done.
enum OfferNews {
    None,
    /// First words: it has to be sent the screen.
    Spoke,
    /// It has the screen.
    HasScreen,
    /// It ended before it had the screen (upstream's shutdown).
    Left,
    /// Too long nothing.
    Expired,
}

/// Every state a session can be in; PLAN.md 13.1 has the transitions.
enum SessionState {
    Serving(Contact),
    /// The old client is served until the offer's client has the screen.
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
            SessionState::Serving(Contact::Detached | Contact::Gone) => "detached",
            SessionState::Replacing(..) => "attaching",
            SessionState::Ended(_) => "ended",
        }
    }
}

/// What `serve` has to do after `Session::handle_events`.
pub enum Event {
    /// Nothing.
    None,
    /// Serve this endpoint from now on: its client has the screen.
    NewClient(Box<ServerConnection>),
    /// `mosh-server kill` asked for the end of the session.
    End,
}

/// The session of this process.
pub struct Session {
    state: SessionState,
    control: Option<ControlSocket>,
    /// When `control` was last looked at.
    checked: u64,
    /// Endpoints of clients that were replaced and may not know it yet, or
    /// that left and wait for the acknowledgement.
    leaving: Vec<ServerConnection>,
    /// The program, shown by `ls` until it sets a title.
    command: String,
    started: u64,
    /// When the user last typed, or attached.
    typed: u64,
    /// When the program last wrote or the user last typed.
    active: u64,
}

/// Sends what is due to a client that is to leave; returns whether it is
/// finished. The input it sends is never looked at.
fn see_off(endpoint: &mut ServerConnection) -> bool {
    // Once upstream's limit for an answer has passed, only a client that
    // speaks again (a laptop that wakes up) is worth a packet: `deliver`.
    if !endpoint.shutdown_ack_timed_out() {
        let _ = endpoint.tick();
    }
    endpoint.shutdown_acknowledged() || endpoint.counterparty_shutdown_ack_sent()
}

/// Gives a datagram to the endpoint whose key fits; returns whether there is
/// one. A client that is to leave is told so again.
fn deliver<'a>(
    datagram: &Datagram,
    endpoints: impl IntoIterator<Item = &'a mut ServerConnection>,
) -> bool {
    for endpoint in endpoints {
        if endpoint.recv_datagram(datagram).is_ok() {
            if endpoint.shutdown_in_progress() {
                let _ = endpoint.tick();
            }
            return true;
        }
    }
    false
}

fn wait_time(endpoint: &mut ServerConnection) -> i32 {
    if endpoint.shutdown_ack_timed_out() {
        i32::MAX
    } else {
        endpoint.wait_time()
    }
}

impl Session {
    /// A new session running `command`. If it cannot be listed it says so
    /// and runs all the same.
    pub fn new(command: &str) -> Session {
        let control = Session::register(None);
        let now = timestamp();
        Session {
            state: SessionState::Serving(Contact::NotYet),
            control,
            checked: now,
            leaving: Vec::new(),
            command: printable(command).chars().take(MAX_TEXT).collect(),
            started: now,
            typed: now,
            active: now,
        }
    }

    fn register(again: Option<u32>) -> Option<ControlSocket> {
        SocketDir::open(true)
            .and_then(|dir| dir.expect("open creates it").register(again))
            .map_err(|e| {
                errln!("mosh-server: this session cannot be listed or attached to: {e}");
            })
            .ok()
    }

    /// Whether it is time for `keep_listed`.
    pub fn socket_check_due(&self) -> bool {
        timestamp() >= self.checked + SOCKET_CHECK
    }

    /// Makes a new control socket if somebody removed the session's; returns
    /// the session's number, which is another one if a new session has taken
    /// the old one meanwhile.
    pub fn keep_listed(&mut self) -> Option<u32> {
        self.checked = timestamp();
        let there = self.control.as_ref().is_some_and(ControlSocket::is_there);
        if !there && !matches!(self.state, SessionState::Ended(_)) {
            let again = self.id();
            self.control = Session::register(again);
        }
        self.id()
    }

    /// The number `mosh --attach` takes; `None` if it cannot be attached to.
    pub fn id(&self) -> Option<u32> {
        self.control.as_ref().map(|c| c.id)
    }

    fn contact(&self) -> Option<Contact> {
        match &self.state {
            SessionState::Serving(contact) | SessionState::Replacing(contact, _) => Some(*contact),
            SessionState::Ended(_) => None,
        }
    }

    /// Whether the current client is there, as far as can be known.
    pub fn client_attached(&self) -> bool {
        self.contact() == Some(Contact::Attached)
    }

    /// Whether the current client will not be heard again.
    pub fn client_gone(&self) -> bool {
        self.contact() == Some(Contact::Gone)
    }

    /// Every transition goes through here; returns the state left.
    fn change(&mut self, state: SessionState) -> SessionState {
        errln!("Session {} -> {}.", self.state.name(), state.name());
        std::mem::replace(&mut self.state, state)
    }

    /// Transition: what the current client's silence means. `silent` is how
    /// long ago it was heard, `None` if no client has ever been.
    pub fn observe_client(&mut self, silent: Option<u64>) {
        if self.client_gone() {
            return; /* its last packets do not bring it back */
        }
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

    /// Transition: the current client has left for good.
    pub fn client_left(&mut self) {
        match &mut self.state {
            SessionState::Serving(_) => {
                self.change(SessionState::Serving(Contact::Gone));
            }
            SessionState::Replacing(contact, _) => *contact = Contact::Gone,
            SessionState::Ended(_) => {}
        }
    }

    /// Transition: a new endpoint was handed out. An unused older one is
    /// closed, and its client told.
    fn offer(&mut self, endpoint: ServerConnection) {
        let Some(contact) = self.contact() else {
            return; /* ended: has no control socket, so never asked */
        };
        let offer = Offer {
            endpoint,
            stage: OfferStage::Waiting,
            made: timestamp(),
        };
        if let SessionState::Replacing(_, older) =
            self.change(SessionState::Replacing(contact, offer))
        {
            self.replace(older.endpoint);
        }
    }

    /// What the offer's client has done since the last call.
    fn offer_news(&self) -> OfferNews {
        let SessionState::Replacing(_, offer) = &self.state else {
            return OfferNews::None;
        };
        let has_screen = offer.endpoint.get_sent_state_acked() != 0;
        match offer.endpoint.get_remote_state_num() {
            // Also when the same packet acknowledges the screen: a client that
            // was closed while the screen was on its way sends that too. Ours
            // acknowledges the screen before it ends a session.
            u64::MAX => OfferNews::Left,
            _ if has_screen => OfferNews::HasScreen,
            _ if offer.time_left() == 0 => OfferNews::Expired,
            1.. if matches!(offer.stage, OfferStage::Waiting) => OfferNews::Spoke,
            _ => OfferNews::None,
        }
    }

    /// Transition Waiting -> Showing: the offer's client is sent the screen.
    fn show_screen(&mut self, terminal: &Complete) {
        if let SessionState::Replacing(_, offer) = &mut self.state {
            let events = &offer.endpoint.get_latest_remote_state().state;
            let screen = terminal.preview(events);
            offer.endpoint.set_current_state(&screen);
            offer.stage = OfferStage::Showing;
        }
    }

    /// Transition: the offer's client does not take the session, which stays
    /// with the client it has. Returns the endpoint.
    fn withdraw_offer(&mut self) -> Option<ServerConnection> {
        let SessionState::Replacing(contact, _) = self.state else {
            return None;
        };
        match self.change(SessionState::Serving(contact)) {
            SessionState::Replacing(_, offer) => Some(offer.endpoint),
            _ => None,
        }
    }

    /// Transition: the offer's client has the screen. Returns its endpoint.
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
            let events = &late.get_latest_remote_state().state;
            let screen = terminal.preview(events);
            late.set_current_state(&screen);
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
        last.set_session_id(self.id());
        endpoint.set_current_state(&last);
        endpoint.start_shutdown();
        self.let_go(endpoint);
    }

    /// Keeps the endpoint of a client that is to leave until it knows.
    fn let_go(&mut self, endpoint: ServerConnection) {
        if self.leaving.len() == MAX_LEAVING {
            self.leaving.remove(0);
        }
        self.leaving.push(endpoint);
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

    /// Every endpoint besides the current client's.
    fn endpoints(&mut self) -> impl Iterator<Item = &mut ServerConnection> {
        let waiting = match &mut self.state {
            SessionState::Replacing(_, offer) => Some(&mut offer.endpoint),
            SessionState::Ended(late) => late.as_mut(),
            SessionState::Serving(_) => None,
        };
        self.leaving.iter_mut().chain(waiting)
    }

    /// Descriptors to poll besides the current endpoint's.
    pub fn add_fds(&mut self, sel: &mut Select) {
        if let Some(control) = &self.control {
            sel.add_fd(control.fd());
        }
        for endpoint in self.endpoints() {
            for fd in endpoint.fds() {
                sel.add_fd(fd);
            }
        }
    }

    /// Milliseconds until something here is due.
    pub fn wait_time(&mut self) -> i32 {
        let news = !matches!(self.offer_news(), OfferNews::None);
        let state = match &mut self.state {
            SessionState::Replacing(..) if news => 0,
            SessionState::Replacing(_, offer) => {
                // at most OFFER_LIFETIME, so the cast is exact
                let left = offer.time_left() as i32;
                match offer.stage {
                    OfferStage::Waiting => left, /* nothing is sent yet */
                    OfferStage::Showing => left.min(offer.endpoint.wait_time()),
                }
            }
            SessionState::Serving(_) | SessionState::Ended(None) => i32::MAX,
            SessionState::Ended(Some(late)) => wait_time(late),
        };
        // at most SOCKET_CHECK
        let check = (self.checked + SOCKET_CHECK).saturating_sub(timestamp()) as i32;
        self.leaving
            .iter_mut()
            .map(wait_time)
            .fold(state.min(check), i32::min)
    }

    /// Reads a datagram from the current client's socket, which `select` found
    /// readable; returns whether it was from that client. If `-p` leaves only
    /// one port, other endpoints share the socket.
    pub fn receive(&mut self, current: &mut ServerConnection) -> Result<bool, Error> {
        let here = current.local_addr()?;
        let mut others = self
            .endpoints()
            .filter(|e| e.local_addr().is_ok_and(|a| a == here))
            .peekable();
        if others.peek().is_none() {
            return current.recv().map(|()| true);
        }
        let datagram = current.read_datagram()?;
        match current.recv_datagram(&datagram) {
            Err(Error::Crypto(e)) if !e.fatal => {
                if deliver(&datagram, others) {
                    Ok(false)
                } else {
                    Err(Error::Crypto(e))
                }
            }
            received => received.map(|()| true),
        }
    }

    /// Reads what arrived on the sockets that are not the current client's.
    /// The address says which endpoints share one: two addresses of this host
    /// can have the same port number.
    fn receive_others(&mut self, sel: &Select, current: Option<&ServerConnection>) {
        let mut done: Vec<SocketAddr> = current
            .and_then(|c| c.local_addr().ok())
            .into_iter()
            .collect();
        let mut endpoints: Vec<&mut ServerConnection> = self.endpoints().collect();
        for i in 0..endpoints.len() {
            let Ok(here) = endpoints[i].local_addr() else {
                continue;
            };
            if done.contains(&here) || !endpoints[i].fds().iter().any(|&fd| sel.read(fd)) {
                continue;
            }
            match endpoints[i].read_datagram() {
                Ok(datagram) => {
                    let there = endpoints
                        .iter_mut()
                        .map(|e| &mut **e)
                        .filter(|e| e.local_addr().is_ok_and(|a| a == here));
                    deliver(&datagram, there);
                }
                Err(e) => errln!("{e}"),
            }
            done.push(here);
        }
    }

    /// After a `select` on `add_fds`: answers requests and moves the other
    /// endpoints along. `current` is the endpoint `serve` uses, whose port
    /// `receive` has read; `None` when the session has ended.
    pub fn handle_events(
        &mut self,
        sel: &Select,
        terminal: &Complete,
        current: Option<&ServerConnection>,
        verbose: u32,
    ) -> Event {
        self.receive_others(sel, current);
        self.leaving.retain_mut(|e| !see_off(e));

        match self.offer_news() {
            OfferNews::None => {}
            OfferNews::Spoke => self.show_screen(terminal),
            OfferNews::HasScreen => {
                if let Some(endpoint) = self.take_over() {
                    // A request that waits is seen again by the next `select`.
                    return Event::NewClient(Box::new(endpoint));
                }
            }
            OfferNews::Left => {
                if let Some(endpoint) = self.withdraw_offer() {
                    self.let_go(endpoint);
                }
            }
            OfferNews::Expired => {
                let spoke = matches!(
                    &self.state,
                    SessionState::Replacing(_, offer) if matches!(offer.stage, OfferStage::Showing)
                );
                if let Some(endpoint) = self.withdraw_offer().filter(|_| spoke) {
                    // It may have the screen and take it for the session.
                    self.replace(endpoint);
                }
            }
        }
        match &mut self.state {
            SessionState::Replacing(_, offer) => {
                // Not before: an empty state would be acknowledged too.
                if matches!(offer.stage, OfferStage::Showing) {
                    if let Err(e) = offer.endpoint.tick() {
                        errln!("{e}");
                    }
                }
            }
            SessionState::Ended(late) => {
                if late.as_mut().is_some_and(see_off) {
                    *late = None;
                }
            }
            SessionState::Serving(_) => {}
        }

        let (Some(control), Some(current)) = (&self.control, current) else {
            return Event::None;
        };
        if sel.read(control.fd()) {
            return self
                .answer_request(terminal, current, verbose)
                .unwrap_or_else(|e| {
                    errln!("Control socket: {e}");
                    Event::None
                });
        }
        Event::None
    }

    fn answer_request(
        &mut self,
        terminal: &Complete,
        current: &ServerConnection,
        verbose: u32,
    ) -> io::Result<Event> {
        let Some(control) = &self.control else {
            return Ok(Event::None);
        };
        let Some((mut stream, line)) = control.accept()? else {
            return Ok(Event::None);
        };
        let mut event = Event::None;
        let words: Vec<&str> = line.split(' ').collect();
        let answer = match words[..] {
            ["list"] => self.describe(terminal),
            ["attach", ip, ports] => {
                let ip = Some(ip).filter(|v| *v != "-");
                let ports = Some(ports).filter(|v| *v != "-");
                match self.make_endpoint(ip, ports, current, verbose) {
                    Ok(endpoint) => match endpoint.port() {
                        Ok(port) => {
                            let answer = format!("ok\nport={port}\nkey={}\n", endpoint.get_key());
                            self.offer(endpoint);
                            answer
                        }
                        Err(e) => format!("error {e}\n"),
                    },
                    Err(e) => format!("error {e}\n"),
                }
            }
            /* `detached`: only if no client would be cut off */
            ["end", which @ ("detached" | "any")] => {
                let unused = matches!(
                    self.state,
                    SessionState::Serving(Contact::Detached | Contact::Gone)
                );
                if which == "any" || unused {
                    event = Event::End;
                    "ok\nended=yes\n".to_string()
                } else {
                    "ok\nended=no\n".to_string()
                }
            }
            _ => "error this session does not know that request\n".to_string(),
        };
        stream.write_all(answer.as_bytes())?;
        Ok(event)
    }

    /// A new endpoint, whose state 0 is a 1x1 screen: the first frame then
    /// always holds the size and a full repaint, whatever the client's size.
    fn make_endpoint(
        &mut self,
        ip: Option<&str>,
        ports: Option<&str>,
        current: &ServerConnection,
        verbose: u32,
    ) -> Result<ServerConnection, String> {
        let make = |ip: Option<&str>, ports: Option<&str>| {
            let mut endpoint =
                ServerConnection::new_server(&Complete::new(1, 1), &UserStream::new(), ip, ports)
                    .map_err(|e| match e {
                    Error::Network(e) => e.to_string(),
                    Error::Crypto(e) => e.to_string(),
                })?;
            endpoint.set_verbose(verbose);
            Ok(endpoint)
        };
        make(ip, ports).or_else(|e: String| {
            // With a fixed `-p PORT` the port is this session's already.
            let mut own = std::iter::once(current).chain(self.endpoints().map(|e| &*e));
            let holder = ports.and_then(|p| own.find(|e| e.listens_on(ip, p)));
            let Some(holder) = holder else {
                return Err(match ip {
                    Some(_) => e,
                    // The session may have it on one address.
                    None => format!("{e} (without an address, the port must be free on all)"),
                });
            };
            let mut endpoint = ServerConnection::new_server_on_port_of(
                holder,
                &Complete::new(1, 1),
                &UserStream::new(),
            )
            .map_err(|e| e.to_string())?;
            endpoint.set_verbose(verbose);
            Ok(endpoint)
        })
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
            "ok\nstate={}\npid={}\nsize={}x{}\nstarted={}\ntyped={}\nactive={}\ntitle={}\ncommand={}\n",
            self.state.name(),
            std::process::id(),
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
            self.handle_events(&sel, terminal, None, 0);
        }
    }
}

/// What the user has not reacted to yet, for the `WAITING FOR YOU` line that
/// `mosh-server ls` prints below a session (PLAN.md 13.3). The text is a
/// program's: the caller cleans and cuts it.
fn waiting_for_you(terminal: &Complete) -> Option<String> {
    let last = terminal.last_unacknowledged_notification()?;
    Some(match last.kind {
        UnacknowledgedKind::Bell => "the bell rang".to_string(),
        UnacknowledgedKind::Notification if last.title.is_empty() => last.body,
        UnacknowledgedKind::Notification if last.body.is_empty() => last.title,
        UnacknowledgedKind::Notification => format!("{}: {}", last.title, last.body),
    })
}
