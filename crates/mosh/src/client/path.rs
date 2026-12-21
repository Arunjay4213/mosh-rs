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
// Ported from: (new; mosh-rs ssh relay, PLAN.md section 13.2)

//! mosh-rs relay (PLAN.md 13.2), not in upstream: which way the client's
//! datagrams travel, straight to the server by UDP or through ssh
//! (`client::relay`), and when that changes. The state is an enum; every
//! transition is one method named after what happened.

use mosh_network::{timestamp, Route, Transport, Way};
use mosh_platform::errln;
use mosh_terminal::Resize;

use super::relay::{Failure, Phase, Relay};
use crate::launcher::shellwords;
use crate::statesync::{Complete, UserStream};

type NetworkType = Transport<UserStream, Complete>;

/* All times in ms; PLAN.md 13.2 says where they come from. */
/// First UDP answer of a session: start ssh after this long without one.
const FIRST_ANSWER: u64 = 600;
/// UDP is dead when data stays unanswered for this long.
const UDP_DEAD: u64 = 3000;
/// Nothing heard for this long: ask (the server speaks every 3 s).
const SILENCE: u64 = 4000;
/// An ssh child that has not reached the relay by then is stopped.
const START_LIMIT: u64 = 20000;
/// The relay is dead when data stays unanswered for this long. Longer than
/// for UDP, because TCP needs time to recover from losses.
const RELAY_DEAD: u64 = 10000;
/// The first probe after switching to the relay.
const FIRST_PROBE: u64 = 5000;
/// Time between UDP probes, and its limit for networks that punish them.
const PROBE_INTERVAL: u64 = 10000;
const PROBE_INTERVAL_MAX: u64 = 300_000;
/// How long a probe's answer may take, plus two round trips: the server
/// delays an acknowledgement by up to 100 ms. Short, because on a network that
/// passes UDP in one direction only, the session stands still meanwhile.
const PROBE_WAIT: u64 = 400;
/// In the trial, UDP is dead after this long plus two round trips.
const TRIAL_DEAD: u64 = 1500;
/// UDP must work for this long before the relay is stopped.
const TRIAL: u64 = 10000;
/// In the trial, how long after an answer to ask again.
const TRIAL_ASK: u64 = 1000;
/// UDP that failed within this time of coming back is probed less often.
const UNSTABLE: u64 = 60000;
/// Longest wait between ssh attempts.
const RETRY_MAX: u64 = 60000;
/// A gap this long between two passes of the client's loop means that the
/// computer slept: the loop runs at least every 3 s.
const SLEPT: u64 = 5000;

/// `mosh --relay=...`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// ssh when UDP does not work.
    Auto,
    /// ssh only.
    Always,
}

/// What the relay is asked about UDP while it carries the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Probe {
    /// The next probe is due at this time.
    Due(u64),
    /// A question went both ways at this time, and so does all that follows
    /// until it is answered or its time is up: mosh repeats what is not
    /// acknowledged, and a repeat by the relay alone would make the server
    /// answer there.
    Asked(u64),
}

enum State {
    /// No relay: upstream behavior.
    Disabled,
    /// Sending by UDP, which has not answered in this session yet.
    ProbingUdp { since: u64 },
    /// UDP works.
    Udp { since: u64 },
    /// UDP does not answer; ssh is starting. Sending by UDP.
    StartingRelay { since: u64, relay: Relay },
    /// Sending through the relay.
    Relay {
        since: u64,
        relay: Relay,
        probe: Probe,
    },
    /// UDP answered a probe: sending by UDP, the relay is kept open.
    TryingUdp { since: u64, relay: Relay },
    /// The relay failed; the next attempt is due at `retry_at`. Sending by UDP.
    RelayDown { retry_at: u64 },
    /// ssh cannot work in this outage. Sending by UDP.
    NoRelay,
}

/// What the client shows the user.
pub enum Notice {
    /// The session now runs over ssh.
    OnRelay,
    /// The session runs over UDP again.
    OnUdp,
    /// UDP does not work and neither does ssh, for this reason.
    NoRelay(String),
}

/// The client's network path.
pub struct Path {
    state: State,
    mode: Mode,
    /// The ssh command lines that start the relay, used in turn.
    commands: Vec<Vec<String>>,
    /// ssh attempts since the relay or UDP last worked.
    attempts: u32,
    /// Why the last attempt failed.
    last_failure: Option<String>,
    probe_interval: u64,

    /// Number of the newest client state the server acknowledged.
    acked: u64,
    /// Since when the server owes an acknowledgement.
    waiting_since: Option<u64>,
    /// When it last acknowledged one.
    answered_at: u64,
    last_step: u64,
    verbose: bool,
}

impl Path {
    /// `mode` and `commands` are `MOSH_RELAY` and `MOSH_RELAY_SSH`, which the
    /// launcher sets; without them there is no relay.
    pub fn new(mode: Option<&str>, commands: Option<&str>, verbose: bool) -> Path {
        let commands: Vec<Vec<String>> = commands
            .unwrap_or_default()
            .lines()
            .map(shellwords)
            .filter(|words| !words.is_empty())
            .collect();
        let mode = match mode {
            _ if commands.is_empty() => None,
            Some("auto") => Some(Mode::Auto),
            Some("always") => Some(Mode::Always),
            _ => None,
        };
        let now = timestamp();
        Path {
            state: match mode {
                None => State::Disabled,
                Some(_) => State::ProbingUdp { since: now },
            },
            mode: mode.unwrap_or(Mode::Auto),
            commands,
            attempts: 0,
            last_failure: None,
            probe_interval: PROBE_INTERVAL,
            acked: 0,
            waiting_since: None,
            answered_at: now,
            last_step: now,
            verbose,
        }
    }

    /// Whether the socket that is readable is only the relay's bridge asking
    /// for `step`; there is nothing to receive then.
    pub fn take_wakeup(&self) -> bool {
        self.relay().is_some_and(Relay::take_wakeup)
    }

    fn relay(&self) -> Option<&Relay> {
        match &self.state {
            State::StartingRelay { relay, .. }
            | State::Relay { relay, .. }
            | State::TryingUdp { relay, .. } => Some(relay),
            _ => None,
        }
    }

    /// Ms until `step` has something to do if nothing arrives.
    pub fn wait_time(&self, network: &mut NetworkType) -> i32 {
        let now = timestamp();
        let until = |t: u64| i32::try_from(t.saturating_sub(now).max(1)).unwrap_or(i32::MAX);
        let quiet_until = until(
            network
                .get_connection()
                .get_last_heard()
                .0
                .saturating_add(SILENCE),
        );
        match self.state {
            State::Disabled | State::NoRelay => i32::MAX,
            State::RelayDown { retry_at } => until(retry_at),
            State::Udp { .. } if self.waiting_since.is_none() => quiet_until,
            State::Relay {
                probe: Probe::Due(at),
                ..
            } if self.waiting_since.is_none() => until(at).min(quiet_until),
            _ => 100,
        }
    }

    /// One pass: call before `Transport::tick` on every pass of the client's
    /// loop. `size` is the terminal's size.
    pub fn step(&mut self, network: &mut NetworkType, size: Resize) -> Option<Notice> {
        if matches!(self.state, State::Disabled) {
            return None;
        }
        let now = timestamp();
        let answered = self.look_for_answer(now, network);
        let waited = self.waiting_since.map_or(0, |t| now - t);
        if network.shutdown_in_progress() {
            /* leave by the way that works */
            if matches!(self.state, State::Relay { .. }) {
                network.get_connection().set_route(Route::Relay);
            }
            return None;
        }
        let round_trip = network.get_connection().get_srtt() as u64;
        let silent = now.wrapping_sub(network.get_connection().get_last_heard().0) >= SILENCE;
        if silent
            && self.waiting_since.is_none()
            && matches!(self.state, State::Udp { .. } | State::Relay { .. })
        {
            ask(network, size);
        }

        match std::mem::replace(&mut self.state, State::Disabled) {
            State::Disabled => None,

            State::ProbingUdp { .. } if answered == Some(Way::Udp) => self.udp_works(now, network),
            State::ProbingUdp { since } => {
                if self.mode == Mode::Always || now - since >= FIRST_ANSWER {
                    self.start_relay(now, network)
                } else {
                    self.stay(State::ProbingUdp { since })
                }
            }

            State::Udp { since } => {
                if waited >= UDP_DEAD {
                    self.udp_died(now, since, network)
                } else {
                    self.stay(State::Udp { since })
                }
            }

            State::StartingRelay { .. } if answered == Some(Way::Udp) => {
                self.udp_works(now, network)
            }
            State::StartingRelay { since, relay } => match relay.phase() {
                Phase::Ready => self.relay_ready(now, relay, network),
                Phase::Ended => self.relay_failed(now, relay.failure(false), network),
                Phase::Starting if now - since >= START_LIMIT => {
                    let why = "ssh did not connect in time".to_string();
                    self.relay_failed(now, Failure::Retry(why), network)
                }
                Phase::Starting => self.stay(State::StartingRelay { since, relay }),
            },

            State::Relay {
                relay,
                probe: Probe::Asked(_),
                ..
            } if answered == Some(Way::Udp) => self.udp_answered_probe(now, relay, network),
            State::Relay {
                since,
                relay,
                probe,
            } => {
                if answered == Some(Way::Relay) && now - since >= TRIAL {
                    self.attempts = 0;
                }
                if relay.phase() == Phase::Ended {
                    let failure = relay.failure(true);
                    self.relay_failed(now, failure, network)
                } else if waited >= RELAY_DEAD {
                    let why = "the ssh connection stopped answering".to_string();
                    self.relay_failed(now, Failure::Retry(why), network)
                } else {
                    let probe =
                        self.probe_udp(now, probe, answered, waited, round_trip, network, size);
                    self.stay(State::Relay {
                        since,
                        relay,
                        probe,
                    })
                }
            }

            State::TryingUdp { since, relay } => {
                if waited >= TRIAL_DEAD + 2 * round_trip {
                    self.udp_trial_failed(now, relay, network)
                } else if now - since >= TRIAL {
                    self.udp_works(now, network)
                } else {
                    if self.waiting_since.is_none() && now - self.answered_at >= TRIAL_ASK {
                        ask(network, size);
                    }
                    self.stay(State::TryingUdp { since, relay })
                }
            }

            State::RelayDown { .. } | State::NoRelay if answered == Some(Way::Udp) => {
                self.udp_works(now, network)
            }
            State::RelayDown { retry_at } if now >= retry_at => self.start_relay(now, network),
            state @ (State::RelayDown { .. } | State::NoRelay) => self.stay(state),
        }
    }

    /// Which way the server's acknowledgement of a newer client state came,
    /// if one did since the last pass. Such an answer proves that both
    /// directions work, which hearing the server does not.
    fn look_for_answer(&mut self, now: u64, network: &mut NetworkType) -> Option<Way> {
        let acked = network.get_sent_state_acked();
        let answered = (acked != self.acked).then(|| network.get_connection().get_last_heard().1);
        self.acked = acked;
        let slept = now - self.last_step > SLEPT;
        self.last_step = now;
        if answered.is_some() {
            self.answered_at = now;
        }
        if answered.is_some() || slept || !network.has_unacked_data() {
            self.waiting_since = None;
        }
        if network.has_unacked_data() && self.waiting_since.is_none() {
            self.waiting_since = Some(now);
        }
        answered
    }

    /* The transitions. */

    fn stay(&mut self, state: State) -> Option<Notice> {
        self.state = state;
        None
    }

    fn enter(&mut self, name: &str, state: State) {
        if self.verbose {
            errln!("[path] {} {name}", timestamp() % 100_000_000);
        }
        self.state = state;
    }

    /// UDP answered: use it, and stop ssh if it runs (the caller has
    /// dropped the relay).
    fn udp_works(&mut self, now: u64, network: &mut NetworkType) -> Option<Notice> {
        network.get_connection().set_relay(None);
        network.get_connection().set_route(Route::Udp);
        self.attempts = 0;
        self.last_failure = None;
        self.enter("Udp", State::Udp { since: now });
        Some(Notice::OnUdp)
    }

    /// Data stayed unanswered in `Udp`.
    fn udp_died(&mut self, now: u64, since: u64, network: &mut NetworkType) -> Option<Notice> {
        if now - since < UNSTABLE {
            self.probe_less_often(2);
        } else {
            self.probe_interval = PROBE_INTERVAL;
        }
        self.start_relay(now, network)
    }

    fn start_relay(&mut self, now: u64, network: &mut NetworkType) -> Option<Notice> {
        let words = &self.commands[self.attempts as usize % self.commands.len()];
        self.attempts += 1;
        if self.mode == Mode::Always {
            network.get_connection().set_route(Route::Relay);
        }
        match Relay::start(words).and_then(|relay| Ok((relay.socket()?, relay))) {
            Ok((socket, relay)) => {
                network.get_connection().set_relay(Some(socket));
                self.enter("StartingRelay", State::StartingRelay { since: now, relay });
                None
            }
            Err(e) => {
                let why = format!("cannot run {}: {e}", words[0]);
                self.relay_failed(now, Failure::GiveUp(why), network)
            }
        }
    }

    fn relay_ready(&mut self, now: u64, relay: Relay, network: &mut NetworkType) -> Option<Notice> {
        network.get_connection().set_route(Route::Relay);
        network.send_now();
        let state = State::Relay {
            since: now,
            relay,
            probe: Probe::Due(now + FIRST_PROBE.max(self.probe_interval / 2)),
        };
        self.waiting_since = None;
        self.enter("Relay", state);
        Some(Notice::OnRelay)
    }

    /// ssh failed or ended (the caller has dropped the relay).
    fn relay_failed(
        &mut self,
        now: u64,
        failure: Failure,
        network: &mut NetworkType,
    ) -> Option<Notice> {
        network.get_connection().set_relay(None);
        if self.mode == Mode::Auto {
            network.get_connection().set_route(Route::Udp);
            network.send_now();
        }
        self.waiting_since = None;
        match failure {
            Failure::Retry(why) => {
                /* at once when the relay had been working */
                let wait = match self.attempts {
                    0 => 0,
                    n => (1000 << (n - 1).min(16)).min(RETRY_MAX),
                };
                self.enter(
                    &format!("RelayDown, retry in {wait} ms: {why}"),
                    State::RelayDown {
                        retry_at: now + wait,
                    },
                );
                self.last_failure = Some(why);
                None
            }
            Failure::GiveUp(why) => {
                self.enter(&format!("NoRelay: {why}"), State::NoRelay);
                self.last_failure = Some(why.clone());
                Some(Notice::NoRelay(why))
            }
        }
    }

    fn udp_answered_probe(
        &mut self,
        now: u64,
        relay: Relay,
        network: &mut NetworkType,
    ) -> Option<Notice> {
        network.get_connection().set_route(Route::Udp);
        self.enter("TryingUdp", State::TryingUdp { since: now, relay });
        None
    }

    fn udp_trial_failed(
        &mut self,
        now: u64,
        relay: Relay,
        network: &mut NetworkType,
    ) -> Option<Notice> {
        self.probe_less_often(2);
        self.relay_ready(now, relay, network)
    }

    fn probe_less_often(&mut self, times: u64) {
        self.probe_interval = (self.probe_interval * times).min(PROBE_INTERVAL_MAX);
    }

    /// In `Relay`: asks by UDP when it is time, and judges a probe that UDP
    /// did not answer. Returns what to do next.
    // The arguments are what `step` read from the state it has taken apart.
    #[allow(clippy::too_many_arguments)]
    fn probe_udp(
        &mut self,
        now: u64,
        probe: Probe,
        answered: Option<Way>,
        waited: u64,
        round_trip: u64,
        network: &mut NetworkType,
        size: Resize,
    ) -> Probe {
        match probe {
            _ if self.mode == Mode::Always => Probe::Due(u64::MAX),
            /* also when ssh stalls: the network may have changed */
            Probe::Due(at) if now >= at || waited >= UDP_DEAD => {
                if network.get_connection().hop_port().is_err() {
                    return Probe::Due(now + self.probe_interval);
                }
                network.get_connection().set_route(Route::Both);
                ask(network, size);
                Probe::Asked(now)
            }
            /* the relay copy did the work: UDP does not reach the server */
            Probe::Asked(_) if answered == Some(Way::Relay) => {
                network.get_connection().set_route(Route::Relay);
                Probe::Due(now + self.probe_interval)
            }
            Probe::Asked(at) if now - at >= PROBE_WAIT + 2 * round_trip => {
                network.get_connection().set_route(Route::Relay);
                /* no answer at all. If ssh is not just slow, the server got
                the UDP copy and answers there, but nothing comes back: a
                datagram through the relay makes it answer here again. */
                network.send_now();
                self.probe_less_often(4);
                Probe::Due(now + self.probe_interval)
            }
            waiting => waiting,
        }
    }

    /* What the client shows. */

    /// While no server has answered yet: the message instead of upstream's
    /// "Nothing received from server on UDP port".
    pub fn connecting_message(&self, port: &str) -> Option<String> {
        match &self.state {
            State::StartingRelay { .. } | State::Relay { .. } => Some(match self.mode {
                Mode::Auto => format!("No answer on UDP port {port}; connecting over ssh..."),
                Mode::Always => "Connecting over ssh...".to_string(),
            }),
            State::RelayDown { .. } | State::NoRelay => Some(format!(
                "No answer on UDP port {port}, and ssh failed: {}",
                self.last_failure.as_deref().unwrap_or("unknown error")
            )),
            _ => None,
        }
    }

    /// Whether ssh is still being tried, so that a session that has not
    /// started yet deserves more than upstream's 15 s.
    pub fn is_starting_relay(&self) -> bool {
        matches!(
            self.state,
            State::StartingRelay { .. } | State::Relay { .. }
        )
    }

    /// Why the last ssh attempt failed.
    pub fn last_failure(&self) -> Option<&str> {
        self.last_failure.as_deref()
    }

    /// The client is leaving: lets the relay deliver what was sent.
    pub fn finish(&mut self) {
        match std::mem::replace(&mut self.state, State::Disabled) {
            State::Relay { relay, .. } => relay.finish(),
            /* these drop the relay, if any, which stops ssh */
            State::StartingRelay { .. }
            | State::TryingUdp { .. }
            | State::Disabled
            | State::ProbingUdp { .. }
            | State::Udp { .. }
            | State::RelayDown { .. }
            | State::NoRelay => {}
        }
    }
}

/// Makes the server owe an acknowledgement, now: a resize to the size the
/// terminal has is data, and changes nothing on the server.
fn ask(network: &mut NetworkType, size: Resize) {
    network.get_current_state().push_back_resize(size);
    network.send_now();
}
