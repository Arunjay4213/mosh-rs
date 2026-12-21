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

//! mosh-rs relay (PLAN.md 13.2), not in upstream: the ssh child that runs
//! `mosh-server relay`, and the bridge between its pipes and a UDP socket on
//! loopback that `Connection` uses like any other. Two threads copy (a pipe
//! cannot be waited on with sockets on Windows), a third keeps the end of
//! what ssh writes to stderr. Nothing here writes to the terminal.
//!
//! An empty datagram is never mosh data. From the bridge it means "look at
//! the phase"; to the bridge it means "no more data, close ssh's stdin".

use std::io::{self, BufRead, BufReader, Read};
use std::net::{Ipv4Addr, UdpSocket};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use mosh_platform::process::{kill_group, spawn_off_terminal};

use crate::relay::{read_frame, write_frame, EXIT_NO_SESSION, GREETING, MAX_DATAGRAM};

/// What may come before the greeting (a login script's output).
const MAX_PREAMBLE: u64 = 64 * 1024;
/// How much of the end of ssh's stderr is kept.
const MAX_ERRORS: usize = 2048;

/// How far the relay has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// ssh is connecting; datagrams are dropped.
    Starting,
    /// The relay has greeted; datagrams are carried.
    Ready,
    /// ssh's output has ended.
    Ended,
}

/// Why a relay ended.
pub enum Failure {
    /// Another attempt may work.
    Retry(String),
    /// The same attempt would fail again.
    GiveUp(String),
}

/// What the threads share with the client.
struct Shared {
    phase: Mutex<Phase>,
    /// None once closed.
    stdin: Mutex<Option<ChildStdin>>,
    /// The end of ssh's stderr.
    errors: Mutex<Vec<u8>>,
    /// The bridge's end of the loopback pair.
    bridge: UdpSocket,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A running ssh child and its bridge. Dropping it kills ssh.
pub struct Relay {
    child: Child,
    /// The client's end of the loopback pair; `Connection` has a clone.
    socket: UdpSocket,
    shared: Arc<Shared>,
}

/// Two UDP sockets on loopback, each connected to the other, so the kernel
/// drops what anyone else sends to them.
fn loopback_pair() -> io::Result<(UdpSocket, UdpSocket)> {
    let a = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let b = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    a.connect(b.local_addr()?)?;
    b.connect(a.local_addr()?)?;
    Ok((a, b))
}

impl Relay {
    /// Runs the ssh command `words`.
    pub fn start(words: &[String]) -> io::Result<Relay> {
        let (socket, bridge) = loopback_pair()?;
        socket.set_nonblocking(true)?;
        /* so that the thread that reads it notices the end of ssh */
        bridge.set_read_timeout(Some(Duration::from_secs(1)))?;

        let (program, args) = words.split_first().ok_or(io::ErrorKind::InvalidInput)?;
        let mut child = spawn_off_terminal(
            Command::new(program)
                .args(args)
                /* for ssh's ProxyCommand, as the launcher */
                .env("SHELL", mosh_platform::process::path_bshell())
                .env("SSH_ASKPASS_REQUIRE", "never")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        )?;
        let shared = Arc::new(Shared {
            phase: Mutex::new(Phase::Starting),
            stdin: Mutex::new(child.stdin.take()),
            errors: Mutex::new(Vec::new()),
            bridge,
        });
        if let Some(stdout) = child.stdout.take() {
            let shared = shared.clone();
            std::thread::spawn(move || {
                shared.relay_to_client(stdout);
                *lock(&shared.phase) = Phase::Ended;
                *lock(&shared.stdin) = None;
                shared.wake_client();
            });
        }
        if let Some(mut stderr) = child.stderr.take() {
            let shared = shared.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 512];
                while let Ok(n @ 1..) = stderr.read(&mut buf) {
                    let mut errors = lock(&shared.errors);
                    errors.extend_from_slice(&buf[..n]);
                    let excess = errors.len().saturating_sub(MAX_ERRORS);
                    errors.drain(..excess);
                }
            });
        }
        {
            let shared = shared.clone();
            std::thread::spawn(move || shared.client_to_relay());
        }
        Ok(Relay {
            child,
            socket,
            shared,
        })
    }

    /// The socket for `Connection`.
    pub fn socket(&self) -> io::Result<UdpSocket> {
        self.socket.try_clone()
    }

    /// How far the relay has come.
    pub fn phase(&self) -> Phase {
        *lock(&self.shared.phase)
    }

    /// Whether the next thing to read on the socket is only the bridge's
    /// "look at the phase", which this takes away.
    pub fn take_wakeup(&self) -> bool {
        matches!(self.socket.peek(&mut [0u8; 1]), Ok(0)) && {
            let _ = self.socket.recv(&mut [0u8; 1]);
            true
        }
    }

    /// The client is leaving: lets ssh deliver what was sent (the last
    /// acknowledgement of a clean exit), for at most a second.
    pub fn finish(mut self) {
        let _ = self.socket.send(&[]);
        self.wait(Duration::from_secs(1));
    }

    fn wait(&mut self, limit: Duration) -> Option<i32> {
        let deadline = Instant::now() + limit;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return status.code(),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                _ => return None,
            }
        }
    }

    /// Why the relay, whose phase is `Ended`, ended. `greeted` is whether it
    /// had been `Ready`.
    pub fn failure(mut self, greeted: bool) -> Failure {
        /* its output has ended, so it is exiting */
        let code = self.wait(Duration::from_millis(500));
        let error = last_line(&lock(&self.shared.errors));
        match code {
            Some(EXIT_NO_SESSION) => {
                Failure::GiveUp("the session is no longer running on the server".to_string())
            }
            Some(255) | None => {
                if ["Permission denied", "Host key verification failed"]
                    .iter()
                    .any(|e| error.contains(e))
                {
                    Failure::GiveUp(format!("ssh cannot log in without asking: {error}"))
                } else {
                    Failure::Retry(error)
                }
            }
            _ if greeted => Failure::Retry(error),
            _ => Failure::GiveUp(
                "the server's mosh-server cannot relay (it needs mosh-rs 0.2)".to_string(),
            ),
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        kill_group(&mut self.child);
    }
}

/// The last line of ssh's stderr, short and without control characters: it
/// can hold what the server sent.
fn last_line(errors: &[u8]) -> String {
    String::from_utf8_lossy(errors)
        .lines()
        .map(|l| l.chars().filter(|c| !c.is_control()).take(100).collect())
        .rfind(|l: &String| !l.trim().is_empty() && !l.starts_with("MOSH IP "))
        .unwrap_or_else(|| "the ssh connection ended".to_string())
}

impl Shared {
    fn wake_client(&self) {
        let _ = self.bridge.send(&[]);
    }

    /// ssh's stdout to the client, until it ends or is not the relay's.
    fn relay_to_client(&self, stdout: ChildStdout) {
        let mut stdout = BufReader::new(stdout);
        if !find_greeting(&mut stdout) {
            return;
        }
        *lock(&self.phase) = Phase::Ready;
        self.wake_client();
        let mut buf = [0u8; MAX_DATAGRAM];
        while let Ok(n @ 1..) = read_frame(&mut stdout, &mut buf) {
            let _ = self.bridge.send(&buf[..n]);
            /* the receipt */
            if !self.write(&[]) {
                return;
            }
        }
    }

    /// The client's datagrams to ssh's stdin.
    fn client_to_relay(&self) {
        let mut buf = [0u8; MAX_DATAGRAM];
        loop {
            match self.bridge.recv(&mut buf) {
                Ok(n @ 1..) => {
                    if *lock(&self.phase) == Phase::Ready && !self.write(&buf[..n]) {
                        return;
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    if *lock(&self.phase) == Phase::Ended {
                        return;
                    }
                }
                /* "close", or the client's socket is gone */
                Ok(_) | Err(_) => {
                    *lock(&self.stdin) = None;
                    return;
                }
            }
        }
    }

    /// Writes a frame to ssh; false once ssh's stdin is closed.
    fn write(&self, datagram: &[u8]) -> bool {
        match &mut *lock(&self.stdin) {
            Some(stdin) => write_frame(stdin, datagram).is_ok(),
            None => false,
        }
    }
}

/// Reads up to and including the greeting line.
fn find_greeting(stdout: &mut BufReader<ChildStdout>) -> bool {
    let mut preamble = stdout.take(MAX_PREAMBLE);
    let mut line = Vec::new();
    loop {
        line.clear();
        match preamble.read_until(b'\n', &mut line) {
            Ok(1..) if line.trim_ascii_end() == GREETING.as_bytes() => return true,
            Ok(1..) => {}
            _ => return false,
        }
    }
}
