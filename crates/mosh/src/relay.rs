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

use std::io::{self, Read, Write};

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
