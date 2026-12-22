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
// Ported from: upstream/scripts/mosh.pl (the `open(my $pipe, "-|")` child
// whose stdout and stderr both go into the pipe, the `while ( <$pipe> )` line
// loop, `close $pipe; waitpid`, and `exec` of the client).

//! Child processes for the launcher, ported from upstream `scripts/mosh.pl`:
//! ssh with stdout and stderr merged into one pipe read by lines, exec, and
//! ignoring SIGHUP in the `--fake-proxy` relay, quoting for the
//! ProxyCommand string ssh runs, and the path of the Bourne shell.

use std::io::{self, BufRead, BufReader, PipeReader, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};

/// A child process whose stdout and stderr are merged into one pipe that we
/// read line by line, as mosh.pl does with `open(STDERR, ">&STDOUT")`.
/// stdin is inherited, so ssh can still ask for passwords and host key
/// confirmation on the terminal.
pub struct LineProcess {
    child: Child,
    reader: BufReader<PipeReader>,
}

/// Spawn `cmd` with stdout and stderr into one pipe and stdin inherited, or
/// fed with `input` and then closed (the server the launcher installs,
/// PLAN.md section 13.4; ssh asks for passwords on the terminal itself).
pub fn spawn_merged(cmd: &mut Command, input: Option<Vec<u8>>) -> io::Result<LineProcess> {
    let (reader, writer) = io::pipe()?;
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::inherit()
    })
    .stdout(writer.try_clone()?)
    .stderr(writer);
    let child = cmd.spawn();
    // `cmd` still holds our copies of the write end; replace them so the
    // pipe reaches end of file when the child exits.
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = child?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // A thread, because the child may write before it has read all of it.
        // A write error means the child ended early; its output says why.
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    Ok(LineProcess {
        child,
        reader: BufReader::new(reader),
    })
}

/// Longest line `read_line` returns in one piece, in bytes.
const MAX_LINE: u64 = 65536;

/// Next line of a remote host's output without its trailing "\n", or None at
/// end of file. A line longer than `MAX_LINE` comes in pieces, so a host that
/// never ends its line cannot fill the memory.
pub fn read_line(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    if reader.take(MAX_LINE).read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    if line.last() == Some(&b'\n') {
        line.pop();
    }
    Ok(Some(line))
}

impl LineProcess {
    /// `read_line` of the child's output (a "\r" from ssh -tt stays).
    pub fn read_line(&mut self) -> io::Result<Option<Vec<u8>>> {
        read_line(&mut self.reader)
    }

    /// `close $pipe; waitpid $pid, 0`: stop reading, then wait for the child.
    pub fn finish(self) -> io::Result<ExitStatus> {
        let LineProcess { mut child, reader } = self;
        drop(reader);
        child.wait()
    }
}

/// The client the launcher runs by default: `mosh-client` (`mosh-client.exe`
/// on Windows) next to the launcher's own executable when that file exists,
/// else `mosh-client` from PATH as mosh.pl line 64. The release archives
/// ship the three binaries side by side in a folder that is usually not on
/// PATH, so the extracted folder runs as is (PLAN.md section 9 item 16).
pub fn default_client_program() -> String {
    if let Ok(exe) = std::env::current_exe() {
        let sibling = exe.with_file_name(format!("mosh-client{}", std::env::consts::EXE_SUFFIX));
        if sibling.is_file() {
            return sibling.to_string_lossy().into_owned();
        }
    }
    "mosh-client".to_string()
}

/// `_PATH_BSHELL`: the shell upstream runs for `system()` and the server's
/// fallback login shell, and that mosh.pl puts in `SHELL` for ssh's
/// ProxyCommand. `/bin/sh` everywhere except Android, which has no
/// `/bin/sh`: there it is `$PREFIX/bin/sh` when Termux's `PREFIX` holds one
/// (Termux builds upstream mosh with that path), else bionic's
/// `_PATH_BSHELL`, `/system/bin/sh` (PLAN.md section 9 item 20).
pub fn path_bshell() -> String {
    #[cfg(target_os = "android")]
    if let Some(prefix) = std::env::var_os("PREFIX") {
        let sh = std::path::Path::new(&prefix).join("bin/sh");
        if sh.is_absolute() && sh.is_file() {
            return sh.to_string_lossy().into_owned();
        }
    }
    if cfg!(target_os = "android") {
        "/system/bin/sh".to_string()
    } else {
        "/bin/sh".to_string()
    }
}

/// Quote one word of the ProxyCommand string for the way this system's ssh
/// runs it. OpenSSH on unix runs ProxyCommand with `$SHELL -c` (mosh.pl
/// sets SHELL=/bin/sh), so the word is single-quoted as mosh.pl's
/// `shell_quote` does. Win32-OpenSSH runs no shell: `ssh_proxy_connect`
/// (sshconnect.c, `FORK_NOT_SUPPORTED`) hands the whole string to its
/// `posix_spawnp`, whose `build_commandline_string`
/// (contrib/win32/win32compat/misc.c) passes it to `CreateProcessW`
/// unchanged when it starts with `"`, and otherwise only adds double quotes
/// around the part up to the first space after `.exe`. Single quotes there
/// become part of the file name (CreateProcessW error 2), so on Windows the
/// word is quoted with `windows_command_line_quote`.
pub fn proxy_command_quote(arg: &str) -> String {
    #[cfg(windows)]
    {
        windows_command_line_quote(arg)
    }
    #[cfg(not(windows))]
    {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// Quote one argument by the Windows command-line rules that
/// `CommandLineToArgvW`, the MSVC runtime and Rust's `std::env::args` use to
/// split a command line: unchanged unless it is empty or has a space, tab or
/// double quote; otherwise wrapped in double quotes, with each `"` written
/// as `\"` and backslashes doubled only where they come right before a `"`
/// or the closing quote. Pure string code, compiled everywhere so it can be
/// checked on any system; only Windows uses it.
pub fn windows_command_line_quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            if c == '"' {
                /* Double the run of backslashes before a quote, then escape the quote. */
                quoted.extend(std::iter::repeat_n('\\', backslashes + 1));
            }
            backslashes = 0;
        }
        quoted.push(c);
    }
    /* Double the trailing backslashes so they do not escape the closing quote. */
    quoted.extend(std::iter::repeat_n('\\', backslashes));
    quoted.push('"');
    quoted
}

/// `$SIG{ 'HUP' } = 'IGNORE'` (mosh.pl line 305): ssh sends SIGHUP to its
/// ProxyCommand when it exits, and the `--fake-proxy` relay ignores it so
/// the copy from stdin to the socket can finish.
/// Windows has no SIGHUP (ssh.exe ends the proxy differently), so this does
/// nothing there.
pub fn ignore_sighup() {
    #[cfg(unix)]
    // SAFETY: SIG_IGN is a valid disposition for SIGHUP; no handler code runs.
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
    }
}

/// mosh-rs relay (PLAN.md 13.2): spawn `cmd` so that it cannot reach the
/// terminal, whatever it does with its own stdio: in a session of its own on
/// unix, so there is no `/dev/tty`, and without a console on Windows. What
/// it starts belongs to its process group.
pub fn spawn_off_terminal(cmd: &mut Command) -> io::Result<Child> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe, and the closure touches no
        // memory of the parent.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
}

/// mosh-rs relay: kill a child of `spawn_off_terminal` that still runs, with
/// its process group (ssh's ProxyCommand), and reap it. On Windows only the
/// child itself; its ProxyCommand ends when its pipes close.
pub fn kill_group(child: &mut Child) {
    if !matches!(child.try_wait(), Ok(None)) {
        return;
    }
    #[cfg(unix)]
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        // SAFETY: plain call. The child is not reaped, so its pid, which is
        // its group's since setsid, cannot belong to anyone else.
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Replace this process with `cmd` (Perl `exec`). Only returns on failure.
/// Windows has no exec: run the command, wait, and exit with its code.
pub fn exec(cmd: &mut Command) -> io::Error {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.exec()
    }
    #[cfg(windows)]
    {
        /* On unix the launcher becomes the client. Here it waits for it, and
        Ctrl+Break reaches both processes: the client turns it into its clean
        shutdown (select.rs), so the waiting launcher ignores it rather than
        exiting first and giving the console back while the client still
        runs. */
        unsafe extern "system" fn ignore_interrupt(ctrl_type: u32) -> windows_sys::core::BOOL {
            use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT};
            i32::from(ctrl_type == CTRL_BREAK_EVENT || ctrl_type == CTRL_C_EVENT)
        }
        // SAFETY: registers a handler with the documented signature; it only
        // compares its argument.
        unsafe {
            windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(ignore_interrupt), 1);
        }
        match cmd.status() {
            Ok(status) => std::process::exit(status.code().unwrap_or(1)),
            Err(e) => e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_without_an_end_comes_in_pieces() {
        let mut endless = BufReader::new(io::repeat(b'x'));
        let piece = read_line(&mut endless).unwrap().unwrap();
        assert_eq!(piece.len() as u64, MAX_LINE);
        let mut text = &b"one\r\n\ntwo"[..];
        let lines: Vec<_> = std::iter::from_fn(|| read_line(&mut text).unwrap()).collect();
        assert_eq!(lines, [&b"one\r"[..], b"", b"two"]);
    }
}
