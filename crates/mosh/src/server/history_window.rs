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
/// Round trips this much longer (ms) than the shortest mean a growing queue.
const QUEUE: f64 = 20.0;
/// For this long after a key (ms) only `LEAST` is allowed.
const TYPING: u64 = 1000;

/// Grows by `LEAST` with every acknowledged part, and is halved when round
/// trips become longer or an acknowledgement does not come.
pub struct HistoryWindow {
    size: usize,
    shortest_rtt: f64,
    /// When the window was last halved, or history last acknowledged.
    last_change: u64,
    last_key: u64,
}

impl HistoryWindow {
    pub fn new(now: u64) -> HistoryWindow {
        HistoryWindow {
            size: LEAST,
            shortest_rtt: f64::MAX,
            last_change: now,
            last_key: 0,
        }
    }

    /// The user typed: the answer goes before history.
    pub fn key_pressed(&mut self, now: u64) {
        self.last_key = now;
    }

    pub fn size(&self, now: u64) -> usize {
        if now < self.last_key + TYPING {
            LEAST
        } else {
            self.size
        }
    }

    /// The client has more of the history.
    pub fn acknowledged(&mut self, now: u64, srtt: f64) {
        self.shortest_rtt = self.shortest_rtt.min(srtt);
        if srtt > self.shortest_rtt + QUEUE {
            self.halve();
        } else {
            self.size = (self.size + LEAST).min(MOST);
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
