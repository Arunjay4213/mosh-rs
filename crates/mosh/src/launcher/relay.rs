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

//! The launcher's part of the ssh relay (PLAN.md 13.2), not in mosh.pl: how
//! the first ssh connection is kept open for it, and the ssh command lines
//! that `mosh-client` runs when UDP does not work.

use super::shell_quote;

/// How long ssh keeps the first connection open for the relay, in seconds.
/// The client starts the relay 0.6 s after it starts; this leaves time for a
/// slow computer.
const KEEP_OPEN: u32 = 15;

/// Whether `mode` is a value of `--relay`.
pub fn is_mode(mode: &str) -> bool {
    ["auto", "always", "never"].contains(&mode)
}

/// The options for the first ssh, after `-S CONTROL`, that keep its
/// connection open. The user's port forwardings are left out, because they
/// would stay open too.
pub fn keep_open_options() -> Vec<String> {
    vec![
        "-oControlMaster=yes".to_string(),
        format!("-oControlPersist={KEEP_OPEN}"),
        "-oClearAllForwardings=yes".to_string(),
    ]
}

/// What the first ssh's ProxyCommand writes to stderr (`MOSH IP` and its
/// errors). ssh sends that to /dev/null when it is to keep the connection
/// open, so it goes through a file. The ProxyCommand removes its name as soon
/// as it runs, and dropping this does if ssh never got that far.
pub struct ProxyReport {
    file: std::fs::File,
    path: String,
}

impl ProxyReport {
    /// Creates the file next to the control socket.
    pub fn new(control: &str) -> std::io::Result<ProxyReport> {
        let path = format!("{control}.log");
        let file = std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create_new(true)
            .open(&path)?;
        Ok(ProxyReport { file, path })
    }

    /// What to append to the ProxyCommand, which `/bin/sh` runs: the file as an
    /// argument, for removing it, and as stderr.
    pub fn proxy_arguments(&self) -> String {
        let path = shell_quote(std::slice::from_ref(&self.path));
        /* `%` starts a token in ProxyCommand */
        let path = path.replace('%', "%%");
        format!(" {path} 2>>{path}")
    }

    /// The lines written since the last call.
    pub fn new_lines(&mut self) -> Vec<Vec<u8>> {
        let mut text = Vec::new();
        let _ = std::io::Read::read_to_end(&mut self.file, &mut text);
        text.split_inclusive(|&b| b == b'\n')
            .map(|l| l.trim_ascii_end().to_vec())
            .collect()
    }
}

impl Drop for ProxyReport {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A path for the first ssh's control socket, in a directory that only the
/// user can write to, or None when ssh could not create one there (it would
/// exit) or there is no such directory.
#[cfg(unix)]
pub fn control_socket() -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;

    let mut name = [0u8; 8];
    mosh_network::crypto::prng::Prng::new()
        .fill(&mut name)
        .ok()?;
    let name = format!("mosh-{:016x}", u64::from_ne_bytes(name));

    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".ssh"));
    [runtime, home].into_iter().flatten().find_map(|directory| {
        let about = std::fs::metadata(&directory).ok()?;
        if !directory.is_absolute() || !about.is_dir() || about.mode() & 0o022 != 0 {
            return None;
        }
        /* ssh first binds PATH.16-random-characters, then renames it */
        let test = directory.join(format!("{name}.0123456789abcdef"));
        UnixListener::bind(&test).ok()?;
        let owner = std::fs::metadata(&test).map(|m| m.uid());
        let _ = std::fs::remove_file(&test);
        if owner.ok()? != about.uid() {
            return None;
        }
        directory.join(&name).to_str().map(str::to_string)
    })
}

/// Windows OpenSSH cannot share connections.
#[cfg(not(unix))]
pub fn control_socket() -> Option<String> {
    None
}

/// How the relay's ssh connections find the server.
pub enum Reach<'a> {
    /// Through this launcher as the ProxyCommand (`--fake-proxy`), which is
    /// given here up to its `--`: first to the address the session was
    /// started on, then to the name again.
    Proxy {
        /// The quoted ProxyCommand prefix.
        command: &'a str,
        /// The session's address.
        ip: &'a str,
        /// The first connection's control socket.
        control: Option<&'a str>,
    },
    /// As the user's ssh configuration says.
    Direct,
}

/// The value of `MOSH_RELAY_SSH`: the ssh command lines that run `relay`, the
/// remote command,
/// one per line, quoted for `shellwords`, to be tried in turn. They never
/// ask the user anything.
pub fn ssh_commands(ssh: &[String], reach: &Reach, userhost: &str, relay: &str) -> String {
    let command = |options: Vec<String>| {
        let mut words = ssh.to_vec();
        words.extend(
            [
                "-T",
                "-a",
                "-x",
                "-oBatchMode=yes",
                "-oConnectTimeout=15",
                "-oClearAllForwardings=yes",
                "-oControlMaster=no",
            ]
            .map(str::to_string),
        );
        words.extend(options);
        words.extend([userhost.to_string(), "--".to_string(), relay.to_string()]);
        shell_quote(&words)
    };
    match reach {
        Reach::Direct => command(Vec::new()),
        Reach::Proxy {
            command: proxy,
            ip,
            control,
        } => {
            let through = |control: &str, host: &str| {
                command(vec![
                    "-S".to_string(),
                    control.to_string(),
                    format!("-oProxyCommand={proxy} --fake-proxy -- {host} %p"),
                ])
            };
            /* `%` starts a token in ProxyCommand; an address can have a zone */
            let first = through(control.unwrap_or("none"), &ip.replace('%', "%%"));
            let second = through("none", "%h");
            format!("{first}\n{second}")
        }
    }
}
