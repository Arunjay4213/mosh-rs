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

//! The per-user directory of control sockets, one per running mosh-server
//! session, through which `mosh-server ls`, `attach` and `kill` reach the
//! session processes (PLAN.md 13.1).
//!
//! The directory is `/tmp/mosh-rs-UID`, mode 0700, and is refused if anybody
//! else could have made it or can enter it. A socket's name is the session's
//! number. Numbers are given out and dead sockets removed under `flock` on
//! the directory, so a socket that refuses connections there has no process
//! behind it.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nix::fcntl::{fcntl, FcntlArg, FdFlag, Flock, FlockArg, OFlag};
use nix::sys::socket::{connect, socket, AddressFamily, SockFlag, SockType, UnixAddr};

/// How long to wait for another process that holds the directory's lock.
const LOCK_WAIT: Duration = Duration::from_secs(2);
/// How long a command waits for a session's answer.
pub const ANSWER_WAIT: Duration = Duration::from_secs(2);
/// How long a session waits for the request after accepting a connection.
/// The request is written right after `connect`, so this is only reached by
/// a process that is stopped or misbehaves.
const REQUEST_WAIT: Duration = Duration::from_millis(200);
/// Longest request and answer in bytes.
const MAX_REQUEST: usize = 512;
const MAX_ANSWER: u64 = 8192;
/// Highest session number.
const MAX_SESSION: u32 = 9999;
/// File in the directory that holds the number given out last. A number is
/// not a socket's name, so nothing takes this for a session.
const LAST_NUMBER: &str = "last";

fn geteuid() -> libc::uid_t {
    // SAFETY: geteuid has no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

fn other(message: String) -> io::Error {
    io::Error::other(message)
}

/// The effective uid of the process at the other end of `stream`.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn peer_uid(stream: &UnixStream) -> io::Result<libc::uid_t> {
    use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
    Ok(getsockopt(stream, PeerCredentials)?.uid())
}

/// The effective uid of the process at the other end of `stream`.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn peer_uid(stream: &UnixStream) -> io::Result<libc::uid_t> {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: the descriptor is open for the call and both pointers are to
    // valid, writable integers.
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(uid)
}

fn check_peer(stream: &UnixStream) -> io::Result<()> {
    if peer_uid(stream)? != geteuid() {
        return Err(other("the other process belongs to another user".into()));
    }
    Ok(())
}

/// What `connect` to a session's socket found.
pub enum Probe {
    /// A session accepted (or will accept) the connection.
    Live(UnixStream),
    /// The session exists but takes no connections: stopped, or its queue is full.
    Busy,
    /// Nothing listens: its process is gone.
    Dead,
}

/// Connects without waiting: a stopped session with a full queue would
/// block a plain `connect` forever.
fn probe(path: &Path) -> io::Result<Probe> {
    let fd: OwnedFd = socket(
        AddressFamily::Unix,
        SockType::Stream,
        SockFlag::empty(),
        None,
    )?;
    fcntl(&fd, FcntlArg::F_SETFD(FdFlag::FD_CLOEXEC))?;
    fcntl(&fd, FcntlArg::F_SETFL(OFlag::O_NONBLOCK))?;
    match connect(fd.as_raw_fd(), &UnixAddr::new(path)?) {
        Ok(()) => {}
        Err(nix::Error::EAGAIN) => return Ok(Probe::Busy),
        Err(nix::Error::ECONNREFUSED) => return Ok(Probe::Dead),
        Err(e) => return Err(e.into()),
    }
    let stream = UnixStream::from(fd);
    check_peer(&stream)?;
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(ANSWER_WAIT))?;
    stream.set_write_timeout(Some(ANSWER_WAIT))?;
    Ok(Probe::Live(stream))
}

/// `probe`, and sends the request `line` at once: a session does not wait
/// for it (`REQUEST_WAIT`).
fn ask(path: &Path, line: &str) -> io::Result<Probe> {
    let mut probe = probe(path)?;
    if let Probe::Live(stream) = &mut probe {
        stream.write_all(format!("{line}\n").as_bytes())?;
    }
    Ok(probe)
}

/// Reads the answer to a request, which ends when the session closes the
/// connection. Empty when the session ended instead.
pub fn read_answer(stream: UnixStream) -> io::Result<String> {
    let mut answer = Vec::new();
    stream.take(MAX_ANSWER).read_to_end(&mut answer)?;
    Ok(String::from_utf8_lossy(&answer).into_owned())
}

/// The user's directory of control sockets.
pub struct SocketDir {
    path: PathBuf,
    dir: File,
}

impl SocketDir {
    /// Opens the directory, making it first if `create`; `None` if it does
    /// not exist. An error if another user could have made it or can use it.
    pub fn open(create: bool) -> io::Result<Option<SocketDir>> {
        let path = match std::env::var_os("MOSH_SERVER_SOCKET_DIR") {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            _ => {
                // Android has no /tmp; Termux sets TMPDIR to its own.
                let base = if cfg!(target_os = "android") {
                    std::env::temp_dir()
                } else {
                    PathBuf::from("/tmp")
                };
                base.join(format!("mosh-rs-{}", geteuid()))
            }
        };
        if create {
            match DirBuilder::new().mode(0o700).create(&path) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
        }
        let dir = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&path)
        {
            Ok(dir) => dir,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !create => return Ok(None),
            Err(e) => {
                return Err(other(format!(
                    "{} is not a directory of yours: {e}",
                    path.display()
                )))
            }
        };
        // Checked on the open descriptor, so it cannot change in between.
        let meta = dir.metadata()?;
        if meta.uid() != geteuid() {
            return Err(other(format!("{} belongs to another user", path.display())));
        }
        if meta.mode() & 0o077 != 0 {
            return Err(other(format!(
                "{} is open to other users (mode {:o}, needs 700)",
                path.display(),
                meta.mode() & 0o777
            )));
        }
        Ok(Some(SocketDir { path, dir }))
    }

    fn lock(&self, wait: Duration) -> io::Result<Flock<File>> {
        let deadline = Instant::now() + wait;
        let mut dir = self.dir.try_clone()?;
        loop {
            match Flock::lock(dir, FlockArg::LockExclusiveNonblock) {
                Ok(lock) => return Ok(lock),
                Err((_, e)) if Instant::now() >= deadline => {
                    return Err(other(format!("cannot lock {}: {e}", self.path.display())))
                }
                Err((d, _)) => dir = d,
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Takes a free session number and listens on its socket: the one after
    /// the number given out last, so that a number the user still remembers
    /// does not name another session. A session whose socket was removed asks
    /// for its own number `again`.
    pub fn register(&self, again: Option<u32>) -> io::Result<ControlSocket> {
        let _lock = self.lock(LOCK_WAIT)?;
        let last_file = self.path.join(LAST_NUMBER);
        let last = std::fs::read_to_string(&last_file)
            .ok()
            .and_then(|s| parse_session(s.trim()))
            .unwrap_or(0);
        let next = (0..MAX_SESSION).map(|n| (last + n) % MAX_SESSION + 1);
        for id in again.into_iter().chain(next) {
            let path = self.path.join(id.to_string());
            if let Ok(meta) = path.symlink_metadata() {
                if !meta.file_type().is_socket() || !matches!(probe(&path), Ok(Probe::Dead)) {
                    continue;
                }
                std::fs::remove_file(&path)?;
            }
            let listener = UnixListener::bind(&path)?;
            listener.set_nonblocking(true)?;
            let meta = path.symlink_metadata()?;
            if again != Some(id) || last < id {
                std::fs::write(&last_file, format!("{id}\n"))?;
            }
            return Ok(ControlSocket {
                id,
                file: (meta.dev(), meta.ino()),
                path,
                listener,
            });
        }
        Err(other(format!("all {MAX_SESSION} session numbers are used")))
    }

    /// Sends the request `line` to session `id`.
    pub fn ask(&self, id: u32, line: &str) -> io::Result<Probe> {
        match ask(&self.path.join(id.to_string()), line) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Probe::Dead),
            asked => asked,
        }
    }

    /// Sends the request `line` to every session, in the order of their
    /// numbers, and removes the sockets of dead ones. Waits at most `wait`,
    /// for the directory's lock; the answers are read afterwards.
    pub fn sessions(&self, line: &str, wait: Duration) -> io::Result<Vec<(u32, Probe)>> {
        let _lock = self.lock(wait)?;
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&self.path)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(parse_session) else {
                continue;
            };
            if !entry.file_type()?.is_socket() {
                continue;
            }
            match self.ask(id, line) {
                Ok(Probe::Dead) => {
                    let _ = std::fs::remove_file(entry.path());
                }
                Ok(probe) => found.push((id, probe)),
                Err(_) => {} /* it ended just now */
            }
        }
        found.sort_by_key(|f| f.0);
        Ok(found)
    }
}

/// A session number as typed by the user: digits only, so it can never
/// name anything outside the directory.
pub fn parse_session(s: &str) -> Option<u32> {
    if s.is_empty() || s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok().filter(|n| *n <= MAX_SESSION)
}

/// A session's own socket.
pub struct ControlSocket {
    /// The session's number.
    pub id: u32,
    path: PathBuf,
    /// Device and inode of the socket file.
    file: (u64, u64),
    listener: UnixListener,
}

impl ControlSocket {
    /// Descriptor to poll for connections.
    pub fn fd(&self) -> RawFd {
        self.listener.as_raw_fd()
    }

    /// Accepts one connection and reads its request line. `None` when nobody
    /// is waiting; an error when the connection was dropped as unusable.
    pub fn accept(&self) -> io::Result<Option<(UnixStream, String)>> {
        let mut stream = match self.listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
            Err(e) => return Err(e),
        };
        check_peer(&stream)?;
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(REQUEST_WAIT))?;
        stream.set_write_timeout(Some(REQUEST_WAIT))?;
        // One read: a request is one write, which a Unix socket delivers
        // whole. So a slow or hostile sender costs one REQUEST_WAIT.
        let mut buf = [0u8; MAX_REQUEST];
        let n = stream.read(&mut buf)?;
        let line = std::str::from_utf8(&buf[..n])
            .ok()
            .and_then(|s| s.strip_suffix('\n'))
            .ok_or_else(|| other("not a request".into()))?;
        Ok(Some((stream, line.to_string())))
    }

    /// Whether the socket file is still there and this session's: somebody
    /// may have emptied the directory, and another session taken the name.
    pub fn is_there(&self) -> bool {
        self.path
            .symlink_metadata()
            .is_ok_and(|meta| (meta.dev(), meta.ino()) == self.file)
    }

    /// Stops listening and removes the socket file.
    pub fn remove(self) {
        if self.is_there() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
