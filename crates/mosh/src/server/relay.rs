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

//! `mosh-server relay -p PORT` (PLAN.md 13.2), not in upstream: carries the
//! client's datagrams between ssh (stdin and stdout) and the UDP port of a
//! mosh session on this host, for networks that block UDP. To the session it
//! is one more client address. It sends only to this host, and on Linux only
//! to a socket of a mosh process of the same user.

use mosh_platform::errln;
use std::ffi::OsString;
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::relay::{read_frame, Outbox, EXIT_NO_SESSION, GREETING, MAX_DATAGRAM};

/// With nothing from the client for this long, it is gone: a client on the
/// relay sends at least every 3 s, and one that tries UDP again keeps the
/// relay for 10 s.
const IDLE_LIMIT: Duration = Duration::from_secs(60);

/// Runs the relay; `args` is what follows `relay`. Returns the exit status.
pub fn main(argv0: &str, args: &[OsString]) -> i32 {
    let port = match args {
        [p, port] if p == "-p" => port.to_str().and_then(|p| p.parse::<u16>().ok()),
        _ => None,
    };
    let Some(port) = port.filter(|&p| p != 0) else {
        errln!("Usage: {argv0} relay -p PORT");
        return 2;
    };
    let session = match connect_to_session(port) {
        Ok(Some(session)) => session,
        Ok(None) => {
            errln!("{argv0}: you have no mosh session on UDP port {port}");
            return EXIT_NO_SESSION;
        }
        Err(e) => {
            errln!("{argv0}: relay: {e}");
            return 1;
        }
    };
    match copy(session) {
        Ok(status) => status,
        Err(e) => {
            errln!("{argv0}: relay: {e}");
            1
        }
    }
}

/// Copies datagrams both ways until one side ends.
fn copy(session: UdpSocket) -> io::Result<i32> {
    /* a File, because std's stdout buffers by line */
    let mut stdout = std::fs::File::from(io::stdout().as_fd().try_clone_to_owned()?);
    /* on a line of its own, whatever a login script printed */
    stdout.write_all(format!("\n{GREETING}\n").as_bytes())?;

    let to_client = Arc::new(Outbox::default());
    let heard = Arc::new(Mutex::new(Instant::now()));
    {
        let (session, to_client, heard) = (session.try_clone()?, to_client.clone(), heard.clone());
        std::thread::spawn(move || {
            from_client(&session, &to_client, &heard);
            /* ssh is gone, or sent something that is not a frame */
            std::process::exit(0);
        });
    }
    {
        let to_client = to_client.clone();
        std::thread::spawn(move || {
            let _ = to_client.write_to(&mut stdout);
            std::process::exit(0);
        });
    }

    /* wake up now and then to look at the idle limit */
    session.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buf = [0u8; MAX_DATAGRAM];
    loop {
        match session.recv(&mut buf) {
            Ok(n) => to_client.push(&buf[..n]),
            /* the session's port was closed */
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => return Ok(EXIT_NO_SESSION),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
        let idle = heard.lock().map_or(Duration::ZERO, |h| h.elapsed());
        if idle > IDLE_LIMIT {
            return Ok(0);
        }
    }
}

/// The client's frames, until stdin ends.
fn from_client(session: &UdpSocket, to_client: &Outbox, heard: &Mutex<Instant>) {
    let mut stdin = io::stdin().lock();
    let mut buf = [0u8; MAX_DATAGRAM];
    while let Ok(n) = read_frame(&mut stdin, &mut buf) {
        if let Ok(mut heard) = heard.lock() {
            *heard = Instant::now();
        }
        if n == 0 {
            to_client.receipt();
        } else {
            /* a full buffer drops the datagram, as the network would; a
            closed port is reported to the other thread's recv too */
            let _ = session.send(&buf[..n]);
            to_client.owe_receipt();
        }
    }
}

/// A socket connected to the user's mosh session on UDP `port` of this
/// host, or None when there is none. Being connected, it receives from the
/// session only.
fn connect_to_session(port: u16) -> io::Result<Option<UdpSocket>> {
    let mut failure = None;
    let ssh = ssh_address();
    let mut addresses = session_addresses(port, ssh)?;
    /* sessions, or a session and the client it had before, can have the same
    port on different addresses; the client uses one address for all */
    addresses.sort_by_key(|a| Some(*a) != ssh);
    for address in addresses {
        let any: IpAddr = if address.is_ipv4() {
            Ipv4Addr::UNSPECIFIED.into()
        } else {
            Ipv6Addr::UNSPECIFIED.into()
        };
        let connected =
            UdpSocket::bind((any, 0)).and_then(|s| s.connect((address, port)).map(|()| s));
        match connected {
            Ok(socket) => return Ok(Some(socket)),
            Err(e) => failure = Some(e),
        }
    }
    failure.map_or(Ok(None), Err)
}

/// This host's address that ssh came in on.
fn ssh_address() -> Option<IpAddr> {
    let connection = std::env::var("SSH_CONNECTION").ok()?;
    let address = connection.split_ascii_whitespace().nth(2)?;
    Some(address.parse::<IpAddr>().ok()?.to_canonical())
}

/// Where a datagram for a socket bound to `bound` can be sent on this host.
#[cfg(target_os = "linux")]
fn reachable(bound: IpAddr) -> Vec<IpAddr> {
    match bound {
        IpAddr::V4(a) if a.is_unspecified() => vec![Ipv4Addr::LOCALHOST.into()],
        /* mosh-server's IPv6 wildcard socket takes IPv4 too */
        IpAddr::V6(a) if a.is_unspecified() => {
            vec![Ipv6Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into()]
        }
        a => vec![a],
    }
}

/// The addresses to reach the session on `port`: from the kernel's table of
/// UDP sockets, those of this user that a mosh process holds.
#[cfg(target_os = "linux")]
fn session_addresses(port: u16, _ssh: Option<IpAddr>) -> io::Result<Vec<IpAddr>> {
    use std::os::unix::fs::MetadataExt;
    let uid = std::fs::metadata("/proc/self")?.uid();
    let mut addresses = Vec::new();
    for table in ["/proc/net/udp", "/proc/net/udp6"] {
        /* no udp6 on a kernel without IPv6 */
        let table = match std::fs::read_to_string(table) {
            Ok(table) => table,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for line in table.lines().skip(1) {
            if let Some(socket) = parse_udp_line(line) {
                if socket.port == port && socket.uid == uid && held_by_mosh(socket.inode) {
                    addresses.extend(reachable(socket.address));
                }
            }
        }
    }
    Ok(addresses)
}

/// One line of `/proc/net/udp` or `udp6`.
#[cfg(target_os = "linux")]
struct UdpLine {
    address: IpAddr,
    port: u16,
    uid: u32,
    inode: u64,
}

/// `sl local_address rem_address st tx:rx tr:tm retrnsmt uid timeout inode
/// ...`; an address is written as 32-bit words in the machine's byte order.
#[cfg(target_os = "linux")]
fn parse_udp_line(line: &str) -> Option<UdpLine> {
    let fields: Vec<&str> = line.split_ascii_whitespace().collect();
    let (address, port) = fields.get(1)?.split_once(':')?;
    let word = |i: usize| {
        let hex = address.get(8 * i..8 * i + 8)?;
        Some(u32::from_str_radix(hex, 16).ok()?.to_ne_bytes())
    };
    let address = if address.len() == 8 {
        IpAddr::from(word(0)?)
    } else {
        let octets = [word(0)?, word(1)?, word(2)?, word(3)?].concat();
        IpAddr::from(<[u8; 16]>::try_from(octets).ok()?)
    };
    Some(UdpLine {
        address,
        port: u16::from_str_radix(port, 16).ok()?,
        uid: fields.get(7)?.parse().ok()?,
        inode: fields.get(9)?.parse().ok()?,
    })
}

/// Whether a process with `mosh` in its name has the socket open. Processes
/// that cannot be read belong to someone else.
#[cfg(target_os = "linux")]
fn held_by_mosh(inode: u64) -> bool {
    let link = format!("socket:[{inode}]");
    let Ok(processes) = std::fs::read_dir("/proc") else {
        return false;
    };
    processes.flatten().any(|process| {
        let path = process.path();
        std::fs::read_to_string(path.join("comm")).is_ok_and(|name| name.contains("mosh"))
            && std::fs::read_dir(path.join("fd")).is_ok_and(|fds| {
                fds.flatten()
                    .any(|fd| std::fs::read_link(fd.path()).is_ok_and(|l| l.as_os_str() == &*link))
            })
    })
}

/// The addresses to reach the session on `port`. Without Linux's table of
/// sockets: the address ssh came in on (`mosh-server new -s` binds it) and
/// loopback, where the port is taken. The owner cannot be checked.
#[cfg(not(target_os = "linux"))]
fn session_addresses(port: u16, ssh: Option<IpAddr>) -> io::Result<Vec<IpAddr>> {
    let loopback = [Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()];
    Ok(ssh
        .into_iter()
        .chain(loopback)
        .filter(|&a| {
            UdpSocket::bind((a, port)).is_err_and(|e| e.kind() == io::ErrorKind::AddrInUse)
        })
        .collect())
}
