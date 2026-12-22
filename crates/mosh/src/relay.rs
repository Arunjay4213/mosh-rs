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

//! mosh-rs relay (PLAN.md 13.2), not in upstream: the byte stream between
//! the client and `mosh-server relay`, which carries mosh's encrypted UDP
//! datagrams over ssh when the network blocks UDP. After the relay's
//! greeting line, both directions are frames: a 2-byte big-endian length and
//! that many bytes. Mosh sends no empty datagrams, so an empty frame is free
//! to mean "receipt for the oldest datagram not yet acknowledged".

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The line that starts the relay's output. The number is the version of
/// the stream; what a login script prints before the line is ignored.
pub const GREETING: &str = "MOSH RELAY 1";

/// The largest datagram carried: mosh's own `Session::RECEIVE_MTU`.
pub const MAX_DATAGRAM: usize = 2048;

/// The exit status of `mosh-server relay` when the port holds no mosh
/// session of the user, or no longer does.
pub const EXIT_NO_SESSION: i32 = 3;

/// Reads one frame into `buf` and returns its length. An oversize frame is
/// an error, because nothing after it can be trusted.
pub fn read_frame(from: &mut impl Read, buf: &mut [u8; MAX_DATAGRAM]) -> io::Result<usize> {
    let mut length = [0u8; 2];
    from.read_exact(&mut length)?;
    let length = usize::from(u16::from_be_bytes(length));
    let Some(datagram) = buf.get_mut(..length) else {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    };
    from.read_exact(datagram)?;
    Ok(length)
}

/// Writes one frame with a single `write`, so ssh sends it as one packet.
pub fn write_frame(to: &mut impl Write, datagram: &[u8]) -> io::Result<()> {
    let length = u16::try_from(datagram.len())
        .ok()
        .filter(|&n| usize::from(n) <= MAX_DATAGRAM)
        .ok_or(io::ErrorKind::InvalidData)?;
    let mut frame = Vec::with_capacity(2 + datagram.len());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(datagram);
    to.write_all(&frame)?;
    to.flush()
}

/// Bytes on their way (sent, no receipt yet) allowed at first, at least,
/// and at most.
const WINDOW_FIRST: usize = 8 * 1024;
const WINDOW_MIN: usize = 4 * 1024;
const WINDOW_MAX: usize = 256 * 1024;
/// A receipt that takes this much longer than the shortest means that
/// datagrams queue on the way.
const QUEUE_DELAY: Duration = Duration::from_millis(100);
/// Mosh stops counting on a datagram after its longest retransmission
/// timeout and ACK_DELAY: 1000 + 100 ms.
const GIVEN_UP: Duration = Duration::from_millis(1100);
/// The datagrams of one mosh instruction follow each other at once;
/// instructions are at least 20 ms apart.
const BURST_GAP: Duration = Duration::from_millis(5);
/// Most receipts in one write.
const RECEIPTS_MAX: usize = 256;
/// Most bytes that wait.
const WAITING_MAX: usize = 4 << 20;

struct Waiting {
    datagram: Vec<u8>,
    arrived: Instant,
    /// Which instruction it belongs to.
    burst: u64,
}

struct Queue {
    waiting: VecDeque<Waiting>,
    waiting_bytes: usize,
    burst: u64,
    last_arrival: Instant,
    /// The instruction the last sent datagram belonged to.
    sending: u64,

    receipts_owed: usize,
    in_flight: VecDeque<(usize, Instant)>,
    bytes_in_flight: usize,
    window: usize,
    shortest: Duration,
    closed: bool,
}

/// One direction's sending side, the same at both ends. TCP would queue
/// without limit, and mosh expects a network that drops: so only a window of
/// bytes, sized by the delay the receipts show, is given to ssh, and what has
/// waited so long that mosh gave it up is skipped, one instruction at a time.
pub struct Outbox {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Default for Outbox {
    fn default() -> Outbox {
        Outbox {
            queue: Mutex::new(Queue {
                waiting: VecDeque::new(),
                waiting_bytes: 0,
                burst: 1,
                last_arrival: Instant::now(),
                sending: 0,
                receipts_owed: 0,
                in_flight: VecDeque::new(),
                bytes_in_flight: 0,
                window: WINDOW_FIRST,
                shortest: Duration::MAX,
                closed: false,
            }),
            changed: Condvar::new(),
        }
    }
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A datagram to send.
    pub fn push(&self, datagram: &[u8]) {
        let mut q = self.lock();
        let now = Instant::now();
        if now - q.last_arrival > BURST_GAP {
            q.burst += 1;
        }
        q.last_arrival = now;
        if q.waiting_bytes + datagram.len() > WAITING_MAX {
            return;
        }
        q.waiting_bytes += datagram.len();
        let burst = q.burst;
        q.waiting.push_back(Waiting {
            datagram: datagram.to_vec(),
            arrived: now,
            burst,
        });
        self.changed.notify_one();
    }

    /// A datagram from the other end was delivered: send a receipt.
    pub fn owe_receipt(&self) {
        self.lock().receipts_owed += 1;
        self.changed.notify_one();
    }

    /// The other end's receipt for the oldest datagram in flight arrived.
    pub fn receipt(&self) {
        let mut q = self.lock();
        let Some((length, sent)) = q.in_flight.pop_front() else {
            return;
        };
        let was_full = q.bytes_in_flight + MAX_DATAGRAM > q.window;
        q.bytes_in_flight -= length;
        let took = sent.elapsed();
        /* the shortest time rises slowly, in case the way became longer */
        q.shortest = if took < q.shortest {
            took
        } else {
            q.shortest + (took - q.shortest) / 128
        };
        if took > q.shortest + QUEUE_DELAY {
            q.window = (q.window - q.window / 8).max(WINDOW_MIN);
        } else if was_full {
            q.window = (q.window + length).min(WINDOW_MAX);
        }
        self.changed.notify_one();
    }

    /// `write_to` returns once what waits is sent.
    pub fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_one();
    }

    /// Writes frames to `to` until `close` or an error.
    pub fn write_to(&self, to: &mut impl Write) -> io::Result<()> {
        let mut q = self.lock();
        loop {
            if q.receipts_owed > 0 {
                let count = q.receipts_owed.min(RECEIPTS_MAX);
                q.receipts_owed -= count;
                drop(q);
                to.write_all(&[0u8; 2 * RECEIPTS_MAX][..2 * count])?;
                to.flush()?;
                q = self.lock();
                continue;
            }
            q.skip_given_up();
            if let Some(datagram) = q.next_in_window() {
                drop(q);
                write_frame(to, &datagram)?;
                q = self.lock();
                continue;
            }
            if q.closed && q.waiting.is_empty() {
                return Ok(());
            }
            q = self.changed.wait(q).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Queue {
    /// When the next instruction has waited longer than mosh counts on it,
    /// only the newest is worth sending: mosh has made it from a state that
    /// the peer has acknowledged. One whose first datagram is already sent is
    /// finished.
    fn skip_given_up(&mut self) {
        let Some(next) = self.waiting.iter().find(|w| w.burst != self.sending) else {
            return;
        };
        if next.arrived.elapsed() <= GIVEN_UP {
            return;
        }
        let (sending, newest) = (self.sending, self.burst);
        self.waiting
            .retain(|w| w.burst == sending || w.burst == newest);
        self.waiting_bytes = self.waiting.iter().map(|w| w.datagram.len()).sum();
    }

    /// Takes the next datagram if the window has room for it.
    fn next_in_window(&mut self) -> Option<Vec<u8>> {
        let length = self.waiting.front()?.datagram.len();
        if self.bytes_in_flight > 0 && self.bytes_in_flight + length > self.window {
            return None;
        }
        let next = self.waiting.pop_front()?;
        self.waiting_bytes -= length;
        self.sending = next.burst;
        self.in_flight.push_back((length, Instant::now()));
        self.bytes_in_flight += length;
        Some(next.datagram)
    }
}
