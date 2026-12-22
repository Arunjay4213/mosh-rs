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
// Ported from: (none; crate root)

//! Port of upstream `src/crypto`, `src/network`, `src/protobufs` and `src/util/timestamp.cc`.
//!
//! Crypto, protocol buffers, and the SSP transport.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Port of `src/crypto`: keys, nonces, OCB sessions, base64, randomness.
pub mod crypto;
pub mod proto;
pub mod timestamp;
/// Port of `src/network`: compression, fragments, the SSP sender and receiver, and the UDP connection.
pub mod transport;

/// Re-exported so users of `proto` can call `encode_to_vec()` / `decode()`.
pub use prost;

pub use crypto::{Base64Key, CryptoError, Message, Nonce, Session};
pub use timestamp::{freeze_timestamp, frozen_timestamp};
pub use transport::network::{
    timestamp, timestamp16, timestamp_diff, Connection, Datagram, Direction, NetworkError, Packet,
    Route, Way,
};
pub use transport::networktransport::Transport;
pub use transport::transportstate::{State, TimestampedState};
pub use transport::Error;
