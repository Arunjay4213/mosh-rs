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
// Ported from: upstream/src/network/network.h, upstream/src/network/network.cc

//! Port of upstream `src/network/network.h` and `network.cc`: the 16-bit
//! wire timestamps, `Packet` (plaintext layout and nonce), and
//! `Connection`, the encrypted UDP connection with port hopping, roaming
//! and RTT estimation. The socket system calls are in
//! `mosh_platform::socket`.

use mosh_platform::errln;
use std::collections::VecDeque;
use std::fmt;
use std::net::{SocketAddr, UdpSocket};

pub use mosh_platform::socket::SocketHandle;
use mosh_platform::socket::{self as sys, last_errno, strerror, SysError};

use super::{dos_detected, Error};
use crate::crypto::{unique, Base64Key, CryptoError, Message, Nonce, Session};
use crate::timestamp::frozen_timestamp;

/// SSP protocol version carried in every `Instruction`.
pub const MOSH_PROTOCOL_VERSION: u32 = 2; /* bumped for echo-ack */

/// The frozen millisecond clock (`frozen_timestamp`).
pub fn timestamp() -> u64 {
    frozen_timestamp()
}

/// The low 16 bits of the clock for the wire; never 0xFFFF, which means "no timestamp".
pub fn timestamp16() -> u16 {
    /* the remainder is below 65536, so the u16 is exact */
    let mut ts = (timestamp() % 65536) as u16;
    if ts == u16::MAX {
        ts = ts.wrapping_add(1);
    }
    ts
}

/// `tsnew - tsold` modulo 2^16.
pub fn timestamp_diff(tsnew: u16, tsold: u16) -> u16 {
    let mut diff = tsnew as i32 - tsold as i32;
    if diff < 0 {
        diff += 65536;
    }
    assert!(diff >= 0);
    assert!(diff <= 65535);
    /* 0..=65535 by the asserts above */
    diff as u16
}

/// `Network::NetworkException`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkError {
    /// The failing call, or a message.
    pub function: String,
    /// errno, or 0.
    pub the_errno: i32,
}

impl NetworkError {
    /// An error for `s_function` with errno `s_errno`.
    pub fn new(s_function: impl Into<String>, s_errno: i32) -> NetworkError {
        NetworkError {
            function: s_function.into(),
            the_errno: s_errno,
        }
    }
}

impl fmt::Display for NetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.function, strerror(self.the_errno))
    }
}

impl std::error::Error for NetworkError {}

impl From<SysError> for NetworkError {
    fn from(e: SysError) -> NetworkError {
        NetworkError::new(e.function, e.errno)
    }
}

/// Which way a packet travels; the top bit of the nonce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Client to server.
    ToServer = 0,
    /// Server to client.
    ToClient = 1,
}

const DIRECTION_MASK: u64 = 1u64 << 63;
const SEQUENCE_MASK: u64 = u64::MAX ^ DIRECTION_MASK;

/// A decrypted datagram (`Network::Packet`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    /// Sequence number (low 63 bits of the nonce).
    pub seq: u64,
    /// Direction (top bit of the nonce).
    pub direction: Direction,
    /// Sender's 16-bit clock, or 0xFFFF for none.
    pub timestamp: u16,
    /// Echo of the peer's timestamp, advanced by how long it was held, or 0xFFFF.
    pub timestamp_reply: u16,
    /// The fragment carried.
    pub payload: Vec<u8>,
}

impl Packet {
    /// An outgoing packet with the next sequence number from `unique()`.
    pub fn new(
        s_direction: Direction,
        s_timestamp: u16,
        s_timestamp_reply: u16,
        s_payload: &[u8],
    ) -> Result<Packet, CryptoError> {
        Ok(Packet {
            seq: unique()?,
            direction: s_direction,
            timestamp: s_timestamp,
            timestamp_reply: s_timestamp_reply,
            payload: s_payload.to_vec(),
        })
    }

    /// Read in packet
    pub fn from_message(message: &Message) -> Result<Packet, CryptoError> {
        if message.text.len() < 2 * 2 {
            return Err(dos_detected(
                "message.text.size() >= 2 * sizeof( uint16_t )",
                "Packet",
            ));
        }
        let seq = message.nonce.val() & SEQUENCE_MASK;
        let direction = if message.nonce.val() & DIRECTION_MASK != 0 {
            Direction::ToClient
        } else {
            Direction::ToServer
        };
        let data = &message.text;
        Ok(Packet {
            seq,
            direction,
            timestamp: u16::from_be_bytes([data[0], data[1]]),
            timestamp_reply: u16::from_be_bytes([data[2], data[3]]),
            payload: data[4..].to_vec(),
        })
    }

    /// Output from packet
    pub fn to_message(&self) -> Message {
        let direction_seq =
            (((self.direction == Direction::ToClient) as u64) << 63) | (self.seq & SEQUENCE_MASK);
        let mut text = Vec::with_capacity(4 + self.payload.len());
        text.extend_from_slice(&self.timestamp.to_be_bytes());
        text.extend_from_slice(&self.timestamp_reply.to_be_bytes());
        text.extend_from_slice(&self.payload);
        Message::new(Nonce::new(direction_seq), text)
    }
}

/// mosh-rs relay (PLAN.md 13.2): the way a client's datagram travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Straight to the server's address.
    Udp,
    /// Through the relay (the client's bridge, ssh, `mosh-server relay`).
    Relay,
}

/// mosh-rs relay (PLAN.md 13.2): where a client sends its datagrams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// To the server's address, as upstream.
    Udp,
    /// To the relay (nowhere while none is attached).
    Relay,
    /// The same ciphertext both ways: the UDP one asks whether UDP works.
    Both,
}

/// mosh-rs (PLAN.md 13.1): one datagram as it arrived, still encrypted, with
/// its sender and whether the network marked it as congested.
pub type Datagram = (Vec<u8>, SocketAddr, bool);

/// The encrypted UDP connection: sockets, port hopping, roaming, and RTT estimation (`Network::Connection`).
pub struct Connection {
    socks: VecDeque<UdpSocket>,
    has_remote_addr: bool,
    remote_addr: Option<SocketAddr>,

    server: bool,

    mtu: i32, /* application datagram MTU */

    key: Base64Key,
    session: Session,

    direction: Direction,
    saved_timestamp: u16,
    saved_timestamp_received_at: u64,
    expected_receiver_seq: u64,

    last_heard: u64,
    last_port_choice: u64,
    last_roundtrip_success: u64, /* transport layer needs to tell us this */

    rtt_hit: bool,
    srtt: f64,
    rttvar: f64,

    /* Error from send()/sendto(). */
    send_error: String,

    /* mosh-rs relay (PLAN.md 13.2), client only: the socket connected to the
    bridge, where to send, and how and when the newest datagram arrived */
    relay: Option<UdpSocket>,
    route: Route,
    last_way: Way,
}

impl Connection {
    /*
     * For IPv4, guess the typical (minimum) header length;
     * fragmentation is not dangerous, just inefficient.
     */
    const IPV4_HEADER_LEN: i32 = 20 /* base IP header */ + 8 /* UDP */;

    /*
     * For IPv6, we don't want to ever have MTU issues, so make a
     * conservative guess about header size.
     */
    const IPV6_HEADER_LEN: i32 = 40 /* base IPv6 header */ + 16 /* 2 minimum-sized extension headers */ + 8 /* UDP */;

    /* Application datagram MTU. For constructors and fallback. */
    const DEFAULT_SEND_MTU: i32 = 500;

    /*
     * IPv4 MTU. Don't use full Ethernet-derived MTU,
     * mobile networks have high tunneling overhead.
     *
     * As of July 2016, VPN traffic over Amtrak Acela wifi seems to be
     * dropped if tunnelled packets are 1320 bytes or larger.  Use a
     * 1280-byte IPv4 MTU for now.
     *
     * We may have to implement ICMP-less PMTUD (RFC 4821) eventually.
     */
    const DEFAULT_IPV4_MTU: i32 = 1280;

    /* IPv6 MTU. Use the guaranteed minimum to avoid fragmentation. */
    const DEFAULT_IPV6_MTU: i32 = 1280;

    const MIN_RTO: u64 = 50; /* ms */
    const MAX_RTO: u64 = 1000; /* ms */

    const PORT_RANGE_LOW: i32 = 60001;
    const PORT_RANGE_HIGH: i32 = 60999;

    const SERVER_ASSOCIATION_TIMEOUT: u64 = 40000;
    const PORT_HOP_INTERVAL: u64 = 10000;

    const MAX_PORTS_OPEN: usize = 10;
    const MAX_OLD_SOCKET_AGE: u64 = 60000;

    const CONGESTION_TIMESTAMP_PENALTY: u16 = 500; /* ms */

    /* Network transport overhead. */
    /// Bytes the connection adds to each payload.
    pub const ADDED_BYTES: i32 = 8 /* seqno/nonce */ + 4 /* timestamps */;

    fn blank(server: bool, key: Base64Key) -> Connection {
        Connection {
            socks: VecDeque::new(),
            has_remote_addr: false,
            remote_addr: None,
            server,
            mtu: Connection::DEFAULT_SEND_MTU,
            key,
            session: Session::new(key),
            direction: if server {
                Direction::ToClient
            } else {
                Direction::ToServer
            },
            saved_timestamp: u16::MAX,
            saved_timestamp_received_at: 0,
            expected_receiver_seq: 0,
            last_heard: u64::MAX,
            last_port_choice: u64::MAX,
            last_roundtrip_success: u64::MAX,
            rtt_hit: false,
            srtt: 1000.0,
            rttvar: 500.0,
            send_error: String::new(),
            relay: None,
            route: Route::Udp,
            last_way: Way::Udp,
        }
    }

    /// Server constructor.
    pub fn new_server(
        desired_ip: Option<&str>,
        desired_port: Option<&str>,
    ) -> Result<Connection, Error> {
        let mut c = Connection::blank(true, Base64Key::new()?);
        c.setup();

        /* The mosh wrapper always gives an IP request, in order
        to deal with multihomed servers. The port is optional. */

        /* If an IP request is given, we try to bind to that IP, but we also
        try INADDR_ANY. If a port request is given, we bind only to that port. */

        /* convert port numbers */
        let mut desired_port_low = -1;
        let mut desired_port_high = -1;

        if let Some(desired_port) = desired_port {
            if !Connection::parse_portrange(
                desired_port,
                &mut desired_port_low,
                &mut desired_port_high,
            ) {
                return Err(NetworkError::new("Invalid port range", 0).into());
            }
        }

        /* try to bind to desired IP first */
        if let Some(desired_ip) = desired_ip {
            match c.try_bind(Some(desired_ip), desired_port_low, desired_port_high) {
                Ok(true) => return Ok(c),
                Ok(false) => {}
                Err(e) => errln!("Error binding to IP {desired_ip}: {e}"),
            }
        }

        /* now try any local interface */
        match c.try_bind(None, desired_port_low, desired_port_high) {
            Ok(true) => return Ok(c),
            Ok(false) => {}
            Err(e) => {
                errln!("Error binding to any interface: {e}");
                return Err(e.into()); /* this time it's fatal */
            }
        }

        Err(NetworkError::new("Could not bind", last_errno()).into())
    }

    /// mosh-rs (PLAN.md 13.1): another server connection on the port of this
    /// one, with a new key of its own. Whichever of them reads a datagram
    /// (`read_datagram`), the one whose key fits takes it (`open_datagram`).
    /// Sequence numbers come from one counter for the whole process, so
    /// neither key ever sees one twice.
    pub fn new_server_on_port_of(other: &Connection) -> Result<Connection, Error> {
        let mut c = Connection::blank(true, Base64Key::new()?);
        c.setup();
        let sock = other
            .sock()
            .try_clone()
            .map_err(|e| NetworkError::new("dup", e.raw_os_error().unwrap_or(0)))?;
        c.socks.push_back(sock);
        c.mtu = other.mtu;
        Ok(c)
    }

    fn try_bind(
        &mut self,
        addr: Option<&str>,
        port_low: i32,
        port_high: i32,
    ) -> Result<bool, NetworkError> {
        let mut local_addr = sys::resolve(addr, "0", true)?;

        let mut search_low = Connection::PORT_RANGE_LOW;
        let mut search_high = Connection::PORT_RANGE_HIGH;

        if port_low != -1 {
            /* low port preference */
            search_low = port_low;
        }
        if port_high != -1 {
            /* high port preference */
            search_high = port_high;
        }

        self.socks.push_back(sys::new_socket(local_addr.is_ipv6())?);

        let mut saved_errno = 0;
        for i in search_low..=search_high {
            /* i is 0..=65535 (parse_portrange checks the range; defaults are 60001..60999), as htons( i ) */
            local_addr.set_port(i as u16);

            let sock = self.socks.back_mut().expect("socket pushed above");
            match sys::bind(sock, &local_addr) {
                Ok(()) => {
                    self.set_mtu(local_addr.is_ipv6());
                    return Ok(true);
                }
                Err(e) => saved_errno = e,
            } // else fallthrough to below code, on last iteration.
        }

        self.socks.pop_back();

        errln!(
            "Failed binding to {}:{}",
            local_addr.ip(),
            local_addr.port()
        );
        Err(NetworkError::new("bind", saved_errno))
    }

    /// Client constructor.
    pub fn new_client(key_str: &str, ip: &str, port: &str) -> Result<Connection, Error> {
        let mut c = Connection::blank(false, Base64Key::from_printable(key_str)?);
        c.setup();

        /* associate socket with remote host and port */
        let remote_addr = sys::resolve(Some(ip), port, false)?;
        c.remote_addr = Some(remote_addr);
        c.has_remote_addr = true;

        c.socks.push_back(sys::new_socket(remote_addr.is_ipv6())?);

        c.set_mtu(remote_addr.is_ipv6());
        Ok(c)
    }

    fn set_mtu(&mut self, ipv6: bool) {
        self.mtu = if ipv6 {
            Connection::DEFAULT_IPV6_MTU - Connection::IPV6_HEADER_LEN
        } else {
            Connection::DEFAULT_IPV4_MTU - Connection::IPV4_HEADER_LEN
        };
    }

    fn setup(&mut self) {
        self.last_port_choice = timestamp();
    }

    fn sock(&self) -> &UdpSocket {
        assert!(!self.socks.is_empty());
        self.socks.back().expect("socks not empty")
    }

    fn new_packet(&mut self, s_payload: &[u8]) -> Result<Packet, CryptoError> {
        let mut outgoing_timestamp_reply = u16::MAX;

        let now = timestamp();

        if now.wrapping_sub(self.saved_timestamp_received_at) < 1000 {
            /* we have a recent received timestamp */
            /* send "corrected" timestamp advanced by how long we held it */
            outgoing_timestamp_reply = self
                .saved_timestamp
                /* truncation intended: upstream adds into a uint16_t; the difference is under 1000 here */
                .wrapping_add(now.wrapping_sub(self.saved_timestamp_received_at) as u16);
            self.saved_timestamp = u16::MAX;
            self.saved_timestamp_received_at = 0;
        }

        Packet::new(
            self.direction,
            timestamp16(),
            outgoing_timestamp_reply,
            s_payload,
        )
    }

    /// Client: send from a new local port from now on. Upstream does this by
    /// itself in `send`; a mosh-rs UDP probe does it too.
    pub fn hop_port(&mut self) -> Result<(), NetworkError> {
        assert!(!self.server);

        self.setup();
        let remote_addr = self.remote_addr.expect("remote_addr_len != 0");

        self.socks
            .push_back(sys::new_socket(remote_addr.is_ipv6())?);

        self.prune_sockets();
        Ok(())
    }

    fn prune_sockets(&mut self) {
        /* don't keep old sockets if the new socket has been working for long enough */
        if self.socks.len() > 1 {
            if timestamp().wrapping_sub(self.last_port_choice) > Connection::MAX_OLD_SOCKET_AGE {
                let num_to_kill = self.socks.len() - 1;
                for _ in 0..num_to_kill {
                    self.socks.pop_front();
                }
            }
        } else {
            return;
        }

        /* make sure we don't have too many receive sockets open */
        if self.socks.len() > Connection::MAX_PORTS_OPEN {
            let num_to_kill = self.socks.len() - Connection::MAX_PORTS_OPEN;
            for _ in 0..num_to_kill {
                self.socks.pop_front();
            }
        }
    }

    /// Encrypts and sends one payload to the peer; records `sendto` failures in `get_send_error`. Clients hop to a new port when no round trip succeeded for 10 s; servers detach after 40 s of silence.
    pub fn send(&mut self, s: &[u8]) -> Result<(), Error> {
        if !self.has_remote_addr {
            return Ok(());
        }

        let px = self.new_packet(s)?;

        let p = self.session.encrypt(&px.to_message())?;

        if self.route != Route::Udp {
            /* mosh-rs relay: a failure means that the bridge is gone, which
            the client's path state learns from the bridge itself */
            if let Some(relay) = &self.relay {
                let _ = relay.send(&p);
            }
        }
        if self.route == Route::Relay {
            return Ok(());
        }

        let remote_addr = self.remote_addr.expect("has_remote_addr");
        let sent = self.sock().send_to(&p, remote_addr);
        if self.route == Route::Both {
            /* a failed probe is not an error to show */
            return Ok(());
        }
        let failed_errno = match sent {
            Ok(n) if n == p.len() => None,
            Ok(_) => Some(last_errno()),
            Err(e) => Some(e.raw_os_error().unwrap_or(0)),
        };
        if let Some(errno) = failed_errno {
            /* Make sendto() failure available to the frontend. */
            self.send_error = format!("sendto: {}", strerror(errno));

            if errno == sys::EMSGSIZE {
                self.mtu = Connection::DEFAULT_SEND_MTU; /* payload MTU of last resort */
            }
        }

        let now = timestamp();
        if self.server {
            if now.wrapping_sub(self.last_heard) > Connection::SERVER_ASSOCIATION_TIMEOUT {
                self.has_remote_addr = false;
                errln!("Server now detached from client.");
            }
        } else {
            /* client */
            if now.wrapping_sub(self.last_port_choice) > Connection::PORT_HOP_INTERVAL
                && now.wrapping_sub(self.last_roundtrip_success) > Connection::PORT_HOP_INTERVAL
            {
                self.hop_port()?;
            }
        }
        Ok(())
    }

    /// Receives and decrypts one datagram from any open socket and returns its payload. Errors when nothing was waiting ("No packet received") or the datagram is rejected.
    pub fn recv(&mut self) -> Result<Vec<u8>, Error> {
        assert!(!self.socks.is_empty());
        for i in 0..self.socks.len() {
            /* a would-block result (EAGAIN/EWOULDBLOCK) moves on to the next socket */
            let received = sys::recv_raw(&self.socks[i], Session::RECEIVE_MTU)?;
            if let Some(payload) = self.recv_one(received, Way::Udp)? {
                /* succeeded */
                self.prune_sockets();
                return Ok(payload);
            }
        }
        if let Some(relay) = &self.relay {
            /* an error means that the bridge is gone, as in send() */
            let received = sys::recv_raw(relay, Session::RECEIVE_MTU).unwrap_or(None);
            if let Some(payload) = self.recv_one(received, Way::Relay)? {
                return Ok(payload);
            }
        }
        Err(NetworkError::new("No packet received", 0).into())
    }

    /// mosh-rs (PLAN.md 13.1): reads a datagram of a port that connections
    /// share. An error if none was waiting, as in `recv`.
    pub fn read_datagram(&mut self) -> Result<Datagram, Error> {
        sys::recv_raw(self.sock(), Session::RECEIVE_MTU)?
            .ok_or_else(|| NetworkError::new("No packet received", 0).into())
    }

    /// mosh-rs (PLAN.md 13.1): what `recv` does with a datagram. An error if
    /// it was not encrypted with this connection's key.
    pub fn open_datagram(&mut self, datagram: &Datagram) -> Result<Vec<u8>, Error> {
        self.recv_one(Some(datagram.clone()), Way::Udp)?
            .ok_or_else(|| NetworkError::new("No packet received", 0).into())
    }

    /// Upstream's `recv_one` after its `recvmsg`. `None`, in and out, is where
    /// upstream throws EAGAIN/EWOULDBLOCK.
    fn recv_one(&mut self, received: Option<Datagram>, way: Way) -> Result<Option<Vec<u8>>, Error> {
        let Some((msg_payload, packet_remote_addr, congestion_experienced)) = received else {
            return Ok(None);
        };

        let p = Packet::from_message(&self.session.decrypt(&msg_payload)?)?;

        /* prevent malicious playback to sender */
        let expected_direction = if self.server {
            Direction::ToServer
        } else {
            Direction::ToClient
        };
        if p.direction != expected_direction {
            return Err(dos_detected(
                "p.direction == ( server ? TO_SERVER : TO_CLIENT )",
                "recv_one",
            )
            .into());
        }

        if p.seq < self.expected_receiver_seq {
            /* don't use (but do return) out-of-order packets for timestamp or targeting */
            return Ok(Some(p.payload));
        }
        /* this is security-sensitive because a replay attack could otherwise
        screw up the timestamp and targeting */
        self.expected_receiver_seq = p.seq + 1;

        if p.timestamp != u16::MAX {
            self.saved_timestamp = p.timestamp;
            self.saved_timestamp_received_at = timestamp();

            if congestion_experienced {
                /* signal counterparty to slow down */
                /* this will gradually slow the counterparty down to the minimum frame rate */
                self.saved_timestamp = self
                    .saved_timestamp
                    .wrapping_sub(Connection::CONGESTION_TIMESTAMP_PENALTY);
                if self.server {
                    errln!("Received explicit congestion notification.");
                }
            }
        }

        if p.timestamp_reply != u16::MAX {
            let now = timestamp16();
            let r = timestamp_diff(now, p.timestamp_reply) as f64;

            if r < 5000.0 {
                /* ignore large values, e.g. server was Ctrl-Zed */
                if !self.rtt_hit {
                    /* first measurement */
                    self.srtt = r;
                    self.rttvar = r / 2.0;
                    self.rtt_hit = true;
                } else {
                    let alpha = 1.0 / 8.0;
                    let beta = 1.0 / 4.0;

                    self.rttvar = (1.0 - beta) * self.rttvar + (beta * (self.srtt - r).abs());
                    self.srtt = (1.0 - alpha) * self.srtt + (alpha * r);
                }
            }
        }

        /* auto-adjust to remote host */
        self.has_remote_addr = true;
        self.last_heard = timestamp();
        self.last_way = way;

        if self.server /* only client can roam */ && self.remote_addr != Some(packet_remote_addr) {
            self.remote_addr = Some(packet_remote_addr);
            errln!(
                "Server now attached to client at {}:{}",
                packet_remote_addr.ip(),
                packet_remote_addr.port()
            );
        }
        Ok(Some(p.payload))
    }

    /// Socket handles to poll for input, oldest first (the relay's last).
    pub fn fds(&self) -> Vec<SocketHandle> {
        self.socks
            .iter()
            .chain(&self.relay)
            .map(sys::socket_handle)
            .collect()
    }

    /// mosh-rs relay: attach the socket connected to the relay's bridge, or
    /// detach it.
    pub fn set_relay(&mut self, relay: Option<UdpSocket>) {
        self.relay = relay;
    }

    /// mosh-rs relay: where to send from now on.
    pub fn set_route(&mut self, route: Route) {
        self.route = route;
    }

    /// mosh-rs relay: when the newest datagram (by sequence number) arrived,
    /// and which way. The time is `u64::MAX` before the first one.
    pub fn get_last_heard(&self) -> (u64, Way) {
        (self.last_heard, self.last_way)
    }

    /// Current application datagram MTU.
    pub fn get_mtu(&self) -> i32 {
        self.mtu
    }

    /// Local port of the newest socket, as a decimal string.
    pub fn port(&self) -> Result<String, NetworkError> {
        Ok(self.local_addr()?.port().to_string())
    }

    /// Address and port of the newest socket. Two server connections have the
    /// same one only if they share a socket (`new_server_on_port_of`): the
    /// system does not bind two sockets to one address and port.
    pub fn local_addr(&self) -> Result<SocketAddr, NetworkError> {
        self.sock()
            .local_addr()
            .map_err(|e| NetworkError::new("getsockname", e.raw_os_error().unwrap_or(0)))
    }

    /// mosh-rs (PLAN.md 13.1): whether datagrams to the address `ip` (`None`:
    /// to every address of this host) and a port in `ports` arrive here.
    pub fn listens_on(&self, ip: Option<&str>, ports: &str) -> bool {
        let (mut low, mut high) = (0, 0);
        let (Ok(here), Ok(mut wanted)) = (self.local_addr(), sys::resolve(ip, "0", true)) else {
            return false;
        };
        wanted.set_port(here.port());
        /* the IPv6 wildcard socket takes IPv4 too */
        let everywhere = here.ip().is_unspecified() && (here.is_ipv6() || wanted.is_ipv4());
        Connection::parse_portrange(ports, &mut low, &mut high)
            && (low..=high).contains(&i32::from(here.port()))
            && (here == wanted || everywhere)
    }

    /// The printable session key.
    pub fn get_key(&self) -> String {
        self.key.printable_key()
    }

    /// Whether a peer address is known.
    pub fn get_has_remote_addr(&self) -> bool {
        self.has_remote_addr
    }

    /// Retransmission timeout in ms from SRTT and RTTVAR, clamped to 50..=1000.
    pub fn timeout(&self) -> u64 {
        /* SRTT and RTTVAR are non-negative and below 5000, so the u64 is exact (upstream: lrint) */
        let rto = (self.srtt + 4.0 * self.rttvar).ceil() as u64;
        rto.clamp(Connection::MIN_RTO, Connection::MAX_RTO)
    }

    /// mosh-rs: whether this is the server's end.
    pub fn is_server(&self) -> bool {
        self.server
    }

    /// mosh-rs: whether a round trip has been measured yet.
    pub fn has_rtt(&self) -> bool {
        self.rtt_hit
    }

    /// Smoothed round-trip time in ms.
    pub fn get_srtt(&self) -> f64 {
        self.srtt
    }

    /// `None` before a server has heard from any client
    /// (upstream: `remote_addr_len == 0`).
    pub fn get_remote_addr(&self) -> Option<SocketAddr> {
        self.remote_addr
    }

    /// The last `sendto` error, for the frontend to show (it clears it).
    pub fn get_send_error(&mut self) -> &mut String {
        &mut self.send_error
    }

    /// Time of the last end-to-end round trip, set by the transport.
    pub fn set_last_roundtrip_success(&mut self, s_success: u64) {
        self.last_roundtrip_success = s_success;
    }

    /// Parses "PORT" or "LOW:HIGH" as upstream does, printing the reason on failure.
    pub fn parse_portrange(
        desired_port: &str,
        desired_port_low: &mut i32,
        desired_port_high: &mut i32,
    ) -> bool {
        /* parse "port" or "portlow:porthigh" */
        *desired_port_low = 0;
        *desired_port_high = 0;
        let s = desired_port.as_bytes();

        /* parse first (only?) port */
        let (value, end, overflow) = crate::crypto::strtol(s);
        if overflow || (end != s.len() && s[end] != b':') {
            errln!("Invalid (low) port number ({desired_port})");
            return false;
        }
        if !(0..=65535).contains(&value) {
            errln!("(Low) port number {value} outside valid range [0..65535]");
            return false;
        }

        /* range-checked to 0..=65535 above */
        *desired_port_low = value as i32;
        if end == s.len() {
            /* not a port range */
            *desired_port_high = *desired_port_low;
            return true;
        }
        /* port range; parse high port */
        let cp = &desired_port[end + 1..];
        let (value, end, overflow) = crate::crypto::strtol(cp.as_bytes());
        if overflow || end != cp.len() {
            errln!("Invalid high port number ({cp})");
            return false;
        }
        if !(0..=65535).contains(&value) {
            errln!("High port number {value} outside valid range [0..65535]");
            return false;
        }

        /* range-checked to 0..=65535 above */
        *desired_port_high = value as i32;
        if *desired_port_low > *desired_port_high {
            errln!(
                "Low port {} greater than high port {}",
                *desired_port_low,
                *desired_port_high
            );
            return false;
        }

        if *desired_port_low == 0 {
            errln!("Low port 0 incompatible with port ranges");
            return false;
        }

        true
    }
}
