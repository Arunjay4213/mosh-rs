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
// Ported from: upstream/src/frontend/mosh-server.cc (the system calls it
// makes directly: sigaction, fork, isatty, tcdrain, the /dev/null redirect,
// pipe, read, write, close, IUTF8, getpwuid, getutxent), and
// utempter_add_record/utempter_remove_record from libutempter's iface.c
// (libutempter 1.2, LGPL-2.1+), which run its helper program. Unix only,
// as mosh-server is.

//! System calls that only mosh-server makes, ported from upstream
//! `src/frontend/mosh-server.cc`. Each is a plain wrapper; the order of the
//! calls and the error handling stay in the caller, as upstream.

use std::ffi::CStr;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd, RawFd};

/// `sigaction( signum, &sa, NULL )` with `sa_handler` SIG_IGN (`ignore`) or
/// SIG_DFL, `sa_flags = 0` and a full `sa_mask`, as mosh-server.cc lines
/// 453-458 and 541-546.
pub fn set_signal_disposition(signum: i32, ignore: bool) -> io::Result<()> {
    // SAFETY: sa is zero-initialized then filled; SIG_IGN and SIG_DFL run no
    // handler code.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = if ignore { libc::SIG_IGN } else { libc::SIG_DFL };
        sa.sa_flags = 0;
        if libc::sigfillset(&mut sa.sa_mask) != 0
            || libc::sigaction(signum, &sa, std::ptr::null_mut()) != 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// `fork()`: Ok(0) in the child, Ok(pid) in the parent.
pub fn fork() -> io::Result<libc::pid_t> {
    // SAFETY: mosh-server has a single thread when it forks, so the child
    // can go on running ordinary code, as upstream's does.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(pid)
}

/// `isatty( fd )`.
pub fn isatty(fd: RawFd) -> bool {
    // SAFETY: isatty only inspects the descriptor.
    unsafe { libc::isatty(fd) == 1 }
}

/// `tcdrain( fd )`; the result is ignored, as upstream.
pub fn tcdrain(fd: RawFd) {
    // SAFETY: tcdrain only waits on the descriptor.
    unsafe { libc::tcdrain(fd) };
}

/// mosh-server.cc lines 496-513: open /dev/null and dup2 it over stdin,
/// stdout and stderr. The error names the failing call ("open", "dup2" or
/// "close") for upstream's `perror`.
pub fn redirect_stdio_to_dev_null() -> Result<(), (&'static str, io::Error)> {
    // SAFETY: plain open/dup2/close on a descriptor this function owns and
    // on the three standard descriptors.
    unsafe {
        let nullfd = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
        if nullfd == -1 {
            return Err(("open", io::Error::last_os_error()));
        }
        if libc::dup2(nullfd, libc::STDIN_FILENO) < 0
            || libc::dup2(nullfd, libc::STDOUT_FILENO) < 0
            || libc::dup2(nullfd, libc::STDERR_FILENO) < 0
        {
            return Err(("dup2", io::Error::last_os_error()));
        }
        if libc::close(nullfd) < 0 {
            return Err(("close", io::Error::last_os_error()));
        }
    }
    Ok(())
}

/// `pipe( pipes )`: (read end, write end). Not close-on-exec, as upstream.
pub fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut pipes = [0 as libc::c_int; 2];
    // SAFETY: pipes has room for the two descriptors.
    if unsafe { libc::pipe(pipes.as_mut_ptr()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both descriptors were just created and nothing else owns them.
    Ok(unsafe {
        (
            OwnedFd::from_raw_fd(pipes[0]),
            OwnedFd::from_raw_fd(pipes[1]),
        )
    })
}

/// `close( fd )`, reporting the error that dropping an `OwnedFd` hides.
pub fn close(fd: impl IntoRawFd) -> io::Result<()> {
    // SAFETY: into_raw_fd gave up ownership, so the descriptor is closed once.
    if unsafe { libc::close(fd.into_raw_fd()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// One `read( fd, buf, len )`: Ok(0) is end of file; EINTR is an error.
pub fn read(fd: &impl AsRawFd, buf: &mut [u8]) -> io::Result<usize> {
    // SAFETY: buf is valid for buf.len() bytes.
    let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(n as usize)
}

/// `read`, and then again while more is waiting and there is room: a pty
/// hands over at most 4 KiB per read. An end of file or error after some data
/// is left for the next call, which meets it again.
pub fn read_waiting(fd: &impl AsRawFd, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = read(fd, buf)?;
    while n > 0 && n < buf.len() && readable_now(fd) {
        match read(fd, &mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(more) => n += more,
        }
    }
    Ok(n)
}

/// Whether `read` would return at once.
fn readable_now(fd: &impl AsRawFd) -> bool {
    let mut p = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: p is one valid pollfd.
    unsafe { libc::poll(&mut p, 1, 0) == 1 }
}

/// One `write( fd, buf, len )`: may write less than `buf`; EINTR is an error.
pub fn write(fd: &impl AsRawFd, buf: &[u8]) -> io::Result<usize> {
    // SAFETY: buf is valid for buf.len() bytes.
    let n = unsafe { libc::write(fd.as_raw_fd(), buf.as_ptr().cast(), buf.len()) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(n as usize)
}

/// mosh-server.cc lines 557-568: set IUTF8 in stdin's termios. The error
/// names the failing call ("tcgetattr" or "tcsetattr"). Returns Ok without
/// doing anything where IUTF8 does not exist (upstream's `HAVE_IUTF8`).
pub fn set_iutf8_stdin() -> Result<(), (&'static str, io::Error)> {
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "cygwin"
    ))]
    // SAFETY: tcgetattr fills the zeroed struct; tcsetattr reads it.
    unsafe {
        let mut child_termios: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(libc::STDIN_FILENO, &mut child_termios) < 0 {
            return Err(("tcgetattr", io::Error::last_os_error()));
        }
        child_termios.c_iflag |= libc::IUTF8;
        if libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &child_termios) < 0 {
            return Err(("tcsetattr", io::Error::last_os_error()));
        }
    }
    Ok(())
}

/// The fields of `getpwuid( getuid() )` that mosh-server reads.
pub struct Passwd {
    /// `pw_name`.
    pub name: String,
    /// `pw_dir`.
    pub dir: String,
    /// `pw_shell`.
    pub shell: String,
}

/// `getpwuid( getuid() )`; the error carries errno for `perror( "getpwuid" )`.
pub fn getpwuid() -> io::Result<Passwd> {
    nix::errno::Errno::clear();
    // SAFETY: getpwuid returns NULL or a pointer to a static struct whose
    // strings are copied out before any other passwd call.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let s = |p: *const libc::c_char| CStr::from_ptr(p).to_string_lossy().into_owned();
        Ok(Passwd {
            name: s((*pw).pw_name),
            dir: s((*pw).pw_dir),
            shell: s((*pw).pw_shell),
        })
    }
}

/// One utmpx record: the fields `warn_unattached` reads.
pub struct UtmpxEntry {
    /// `ut_type == USER_PROCESS`.
    pub user_process: bool,
    /// `ut_user`.
    pub user: String,
    /// `ut_host`.
    pub host: String,
    /// `ut_line`.
    pub line: String,
}

/// `while ( struct utmpx* entry = getutxent() )`, collected. As upstream,
/// neither `setutxent` nor `endutxent` is called.
///
/// On Linux the utmp file is read directly instead of through `getutxent`:
/// musl's `getutxent` is a stub that always returns NULL, so a static musl
/// `mosh-server` would never see a detached session. Reading the file the
/// same way in both builds keeps glibc and musl identical. Upstream's
/// glibc reads `_PATH_UTMP`, `/var/run/utmp`, which is a link to
/// `/run/utmp` on current systems.
///
/// Record layout, glibc `struct utmpx` from `<utmpx.h>`, measured on devbox
/// with `offsetof`/`sizeof` (gcc for aarch64, x86_64-linux-gnu-gcc run under
/// qemu-x86_64, and gcc in armhf Debian 12 and 13 containers for 32-bit ARM):
/// `ut_type` short at 0, `ut_line` char[32] at 8, `ut_user` char[32] at 44,
/// `ut_host` char[256] at 76, identical on all three. The record size
/// differs: x86_64 keeps 32-bit `ut_session` and `ut_tv` for compatibility
/// with 32-bit programs (`__WORDSIZE_TIME64_COMPAT32`), so its record is 384
/// bytes; armhf has the same 32-bit fields (`__WORDSIZE_TIME64_COMPAT32` is 1
/// there too, and `_TIME_BITS=64`, Debian 13's default, leaves the record
/// unchanged), so its record is 384 bytes as well; aarch64 has a 64-bit
/// `long` session and `timeval`, so its record is 400 bytes (devbox's
/// `/run/utmp` parses as 48 records of 400 bytes, all with a valid
/// `ut_type`). The file is written in the machine's byte order. A file whose size is not a whole number of records
/// was not written with this layout, so it yields no records, as
/// `getutxent` yields none for a file it cannot use (PLAN 9 item 15).
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm")
))]
pub fn getutxent_all() -> Vec<UtmpxEntry> {
    #[cfg(any(target_arch = "x86_64", target_arch = "arm"))]
    const RECORD: usize = 384;
    #[cfg(target_arch = "aarch64")]
    const RECORD: usize = 400;
    const UT_TYPE: usize = 0;
    const UT_LINE: (usize, usize) = (8, 32);
    const UT_USER: (usize, usize) = (44, 32);
    const UT_HOST: (usize, usize) = (76, 256);

    fn field(record: &[u8], (at, len): (usize, usize)) -> String {
        let bytes = &record[at..at + len];
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(len);
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    }
    // As getutxent, an unreadable file means no records.
    let data = std::fs::read("/run/utmp")
        .or_else(|_| std::fs::read("/var/run/utmp"))
        .unwrap_or_default();
    if !data.len().is_multiple_of(RECORD) {
        return Vec::new();
    }
    data.as_chunks::<RECORD>()
        .0
        .iter()
        .map(|r| {
            let ut_type = i16::from_ne_bytes([r[UT_TYPE], r[UT_TYPE + 1]]);
            UtmpxEntry {
                user_process: ut_type == libc::USER_PROCESS,
                user: field(r, UT_USER),
                host: field(r, UT_HOST),
                line: field(r, UT_LINE),
            }
        })
        .collect()
}

/// No records on Android: it keeps no utmp file, and bionic before API 26
/// (Termux builds for 24) has no `getutxent` (PLAN.md section 9 item 20).
#[cfg(target_os = "android")]
pub fn getutxent_all() -> Vec<UtmpxEntry> {
    Vec::new()
}

/// `while ( struct utmpx* entry = getutxent() )`, collected, on systems
/// whose utmp file layout is not known here (see the Linux version above).
#[cfg(not(any(
    target_os = "android",
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm")
    )
)))]
pub fn getutxent_all() -> Vec<UtmpxEntry> {
    // c_char is i8 on x86_64 and u8 on aarch64, so the cast is needed on one.
    #[allow(clippy::unnecessary_cast)]
    fn field(chars: &[libc::c_char]) -> String {
        let bytes: Vec<u8> = chars
            .iter()
            .take_while(|&&c| c != 0)
            .map(|&c| c as u8)
            .collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }
    let mut entries = Vec::new();
    loop {
        // SAFETY: getutxent returns NULL or a pointer to a static record
        // that is copied out before the next call.
        let entry = unsafe { libc::getutxent() };
        if entry.is_null() {
            break;
        }
        // SAFETY: non-null and valid until the next getutxent call.
        let e = unsafe { &*entry };
        entries.push(UtmpxEntry {
            user_process: e.ut_type == libc::USER_PROCESS,
            user: field(&e.ut_user),
            host: field(&e.ut_host),
            line: field(&e.ut_line),
        });
    }
    entries
}

/// Where libutempter's setgid helper is installed: libutempter runs
/// `LIBEXECDIR "/utempter/utempter"`, and LIBEXECDIR is chosen when the
/// distribution builds it. Debian and Ubuntu use the multiarch directory,
/// Fedora and RHEL `/usr/libexec`, Arch and openSUSE `/usr/lib`, older
/// 64-bit RPM systems `/usr/lib64`. NixOS's `programs.mosh` module installs
/// a setgid wrapper of the helper at `/run/wrappers/bin/utempter`. The first
/// that exists is used, found once.
#[cfg(target_os = "linux")]
fn utempter_helper() -> Option<&'static std::path::Path> {
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;
    static HELPER: OnceLock<Option<PathBuf>> = OnceLock::new();
    HELPER
        .get_or_init(|| {
            /* the Debian multiarch name of this machine's architecture */
            let triplet = match std::env::consts::ARCH {
                "x86" => "i386-linux-gnu".to_string(),
                "arm" => "arm-linux-gnueabihf".to_string(),
                "powerpc64" if cfg!(target_endian = "little") => {
                    "powerpc64le-linux-gnu".to_string()
                }
                arch => format!("{arch}-linux-gnu"),
            };
            [
                format!("/usr/lib/{triplet}/utempter/utempter"),
                "/usr/libexec/utempter/utempter".to_string(),
                "/usr/lib/utempter/utempter".to_string(),
                "/usr/lib64/utempter/utempter".to_string(),
                "/run/wrappers/bin/utempter".to_string(),
            ]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
        })
        .as_deref()
        .map(Path::new)
}

/// libutempter's `execute_helper( master_fd, argv )` (iface.c): runs the
/// helper with the pty master as its stdin and stdout, SIGCHLD set to
/// SIG_DFL with SA_RESTART while it runs so its status can be collected,
/// and returns whether it exited 0. The helper records this process
/// (its parent, `getppid()`) for the pty whose master it is given.
/// libutempter's retry with the saved group ID after EACCES only matters
/// for a setgid caller, which mosh-server is not.
#[cfg(target_os = "linux")]
fn utempter_execute_helper(master: std::os::fd::BorrowedFd<'_>, args: &[&str]) -> bool {
    use std::process::{Command, Stdio};
    let Some(helper) = utempter_helper() else {
        return false;
    };
    // SAFETY: both structs are zero-initialized then filled; SIG_DFL runs no
    // handler code, and the saved action is restored below.
    let saved = unsafe {
        let mut saved: libc::sigaction = std::mem::zeroed();
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = libc::SIG_DFL;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        if libc::sigaction(libc::SIGCHLD, &action, &mut saved) < 0 {
            return false;
        }
        saved
    };
    let status = (|| {
        let stdin = master.try_clone_to_owned().ok()?;
        let stdout = master.try_clone_to_owned().ok()?;
        Command::new(helper)
            .args(args)
            .stdin(Stdio::from(stdin))
            .stdout(Stdio::from(stdout))
            .status()
            .ok()
    })();
    // SAFETY: restores the action saved above.
    unsafe { libc::sigaction(libc::SIGCHLD, &saved, std::ptr::null_mut()) };
    status.is_some_and(|s| s.success())
}

/// `utempter_add_record( master_fd, hostname )`: adds a utmp and wtmp
/// record for the pty of `master` with host field `hostname`, through
/// libutempter's setgid helper, as the library does (mosh-server cannot
/// link libutempter: the release build is a static musl binary). Returns
/// whether the helper succeeded; when no helper is installed nothing is
/// written and it returns false, as a mosh-server built without utempter
/// writes nothing (PLAN 9 item 2). Linux only; elsewhere it does nothing.
pub fn utempter_add_record(master: std::os::fd::BorrowedFd<'_>, hostname: &str) -> bool {
    #[cfg(target_os = "linux")]
    return utempter_execute_helper(master, &["add", hostname]);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (master, hostname);
        false
    }
}

/// `utempter_remove_record( master_fd )`: marks the utmp record of the pty
/// of `master` dead and appends the logout to wtmp, through the helper as
/// `utempter_add_record`.
pub fn utempter_remove_record(master: std::os::fd::BorrowedFd<'_>) -> bool {
    #[cfg(target_os = "linux")]
    return utempter_execute_helper(master, &["del"]);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = master;
        false
    }
}
