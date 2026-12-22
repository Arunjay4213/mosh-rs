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
// Ported from: (new; mosh-rs scrollback, PLAN.md section 13.5)

//! mosh-rs scrollback (PLAN.md 13.5), not in upstream: how many bytes of
//! history may be on the way to the client. More gets history there sooner;
//! too much makes a slow link's queue long, and every key waits in that
//! queue. A large diff is also many datagrams, and one lost datagram loses
//! all of it, the screen included.

use mosh_network::transport::transportsender::ACK_DELAY;

use crate::statesync::ScrolledRing;

/// Always allowed.
const LEAST: usize = ScrolledRing::WINDOW;
const MOST: usize = ScrolledRing::MAX_WINDOW;
/// How long (ms) history may wait in the link's queue: so long a key waits
/// behind it when the user begins to type.
const QUEUE: u64 = 50;
/// For this long after a key (ms) the window does not grow.
const TYPING: u64 = 1000;

/// Grows by `LEAST` with every acknowledged part, shrinks when parts take
/// longer to be acknowledged, and is halved when an acknowledgement does not
/// come.
pub struct HistoryWindow {
    size: usize,
    /// The shortest round trip (ms), and the shortest time from sending a
    /// part to its acknowledgement, which includes the time the link needs.
    shortest_rtt: u64,
    shortest: u64,
    /// When the window was last halved, or history last acknowledged.
    last_change: u64,
    /// When a part last took too long.
    last_cut: u64,
    last_key: u64,
}

impl HistoryWindow {
    pub fn new(now: u64) -> HistoryWindow {
        HistoryWindow {
            size: LEAST,
            shortest_rtt: u64::MAX,
            shortest: u64::MAX,
            last_change: now,
            last_cut: 0,
            last_key: 0,
        }
    }

    /// The user typed: the answer goes before history. The window grows again
    /// step by step, because what the link carries at once was not tried
    /// meanwhile.
    pub fn key_pressed(&mut self, now: u64) {
        self.last_key = now;
        self.size = LEAST;
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// The client has more of the history, which was sent at `sent`.
    pub fn acknowledged(&mut self, now: u64, sent: u64, srtt: f64) {
        let took = now.saturating_sub(sent);
        /* a part that was sent twice seems to take less than a round trip */
        self.shortest_rtt = self.shortest_rtt.min(srtt as u64);
        self.shortest = self.shortest.min(took).max(self.shortest_rtt);
        if took <= self.shortest + QUEUE {
            if now >= self.last_key + TYPING {
                self.size = (self.size + LEAST).min(MOST);
            }
        } else if sent >= self.last_cut {
            /* once for all that was sent before the window became smaller */
            let fits = self.size as u64 * (self.shortest + QUEUE) / took;
            self.size = (fits as usize).max(LEAST);
            self.last_cut = now;
        }
        self.last_change = now;
    }

    /// Some published history is not acknowledged yet.
    pub fn outstanding(&mut self, now: u64, timeout: u64) {
        if now > self.last_change + timeout + ACK_DELAY {
            self.halve();
            self.last_change = now;
        }
    }

    /// Nothing is on the way, so nothing is late.
    pub fn idle(&mut self, now: u64) {
        self.last_change = now;
    }

    fn halve(&mut self) {
        self.size = (self.size / 2).max(LEAST);
    }
}
