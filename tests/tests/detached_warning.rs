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
// Ported from: (new; no upstream test). The behavior checked is upstream
// src/frontend/mosh-server.cc `warn_unattached`.
//
// The detached-session warning. The apt mosh 1.4.0 `mosh-server` (built
// with utempter) leaves a detached session with a `mosh [PID]` utmp record.
// Then each server under test starts a login-shell session, and the
// screen a client sees must carry upstream's warning naming that session:
// first the real mosh-server from PATH itself, then ours from target/release
// (glibc), then the static musl build when it has been built
// (scripts/build-release.sh). Our warning text must equal the C++ one.
//
// Each server is started on a pseudoterminal (`script`), as under
// `ssh -t`, which is how the `mosh` launcher runs it. That matters for the
// C++ server: it prints the motd and the warning with stdio in the session
// child and then execs the shell without flushing. When `mosh-server new`
// started with stdout not a terminal (a pipe or file), glibc made stdout
// fully buffered, and that buffer is lost at the exec: no motd, no warning.
//
// Every mosh session of this user that is waiting for its client counts
// as detached, so the test holds /tmp/mosh-rs-interop.lock (the lock of
// tests/interop.sh and tools/bench) to keep their sessions away.
//
// The second test checks the utmp records themselves, which mosh-rs writes
// through libutempter's helper program (PLAN 9.2): the C++ server and ours
// run side by side, and for each `who` must show `mosh [PID]` while no client
// is attached, `127.0.0.1 via mosh [PID]` once one is, `mosh [PID]` again 30
// seconds after the client is killed (so a new login warns about both
// sessions), and nothing after the server exits. It skips when the helper
// is not installed (apt install libutempter0).
//
// Linux only (utmp layout, utempter). UDP ports 61400-61409.

#![cfg(target_os = "linux")]

use std::fs::OpenOptions;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn release_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let status = Command::new(env!("CARGO"))
            .args(["build", "--release", "-p", "mosh", "--bin", "mosh-server"])
            .current_dir(root())
            .status()
            .expect("run cargo build");
        assert!(status.success(), "cargo build failed");
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root().join("target"));
        target
            .join("release")
            .canonicalize()
            .expect("target/release")
    })
    .clone()
}

/// The pid of a detached server from `[mosh-server detached, pid = N]`.
fn detached_pid(output: &str) -> Option<i32> {
    output
        .lines()
        .find_map(|l| l.trim().strip_prefix("[mosh-server detached, pid = "))
        .and_then(|r| r.trim_end_matches(']').parse().ok())
}

fn connect_key(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|l| l.trim().strip_prefix("MOSH CONNECT "))
        .and_then(|r| r.split_whitespace().nth(1))
        .map(str::to_string)
}

/// SIGTERM, then SIGKILL after `grace`. The C++ server removes its utmp
/// record on SIGTERM; SIGKILL would leave a stale `mosh [PID]` record.
fn stop(pid: i32, grace: Duration) {
    // SAFETY: kill(2) on a pid this test started.
    unsafe { libc::kill(pid, libc::SIGTERM) };
    let start = Instant::now();
    while Path::new(&format!("/proc/{pid}")).exists() && start.elapsed() < grace {
        sleep(Duration::from_millis(100));
    }
    // SAFETY: as above.
    unsafe { libc::kill(pid, libc::SIGKILL) };
}

/// A detached session (no client attached) that stops on drop.
struct Detached {
    pid: i32,
}

impl Drop for Detached {
    fn drop(&mut self) {
        stop(self.pid, Duration::from_secs(5));
    }
}

/// Starts `server new -i 127.0.0.1 -p PORT` (login shell, so motd and the
/// warning) on a pty, attaches the real `mosh-client` in a 120x60 tmux pane,
/// and returns the warning block from the screen: the lines from
/// "Mosh: You have" up to the first empty line. The server looks for
/// attachable sessions in an empty directory: the ones it finds get a line of
/// their own instead of upstream's warning (PLAN 13.1; tested in attach.rs).
fn warning_seen(name: &str, server: &str, port: u16) -> Vec<String> {
    let sockets =
        std::env::temp_dir().join(format!("mosh-rs-detached-{name}-{}.d", std::process::id()));
    let out = Command::new("script")
        .args([
            "-qec",
            &format!("{server} new -i 127.0.0.1 -p {port}"),
            "/dev/null",
        ])
        .env("MOSH_SERVER_SOCKET_DIR", &sockets)
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::null())
        .output()
        .expect("run script");
    let text = String::from_utf8_lossy(&out.stdout).replace('\r', "");
    let key = connect_key(&text).unwrap_or_else(|| panic!("[{name}] no MOSH CONNECT: {text}"));
    let pid = detached_pid(&text).unwrap_or_else(|| panic!("[{name}] no detached pid: {text}"));

    let socket = std::env::temp_dir().join(format!(
        "mosh-rs-detached-{name}-{}.sock",
        std::process::id()
    ));
    let status = Command::new("tmux")
        .args(["-f", "/dev/null", "-S"])
        .arg(&socket)
        .args(["new-session", "-d", "-x", "120", "-y", "60"])
        .args([
            "env",
            &format!("MOSH_KEY={key}"),
            "TERM=xterm-256color",
            "LANG=C.UTF-8",
            &mosh_tests::upstream::get().client,
            "127.0.0.1",
            &port.to_string(),
        ])
        .status()
        .expect("run tmux");
    assert!(status.success(), "tmux new-session failed");
    let capture = || {
        let o = Command::new("tmux")
            .arg("-S")
            .arg(&socket)
            .args(["capture-pane", "-p"])
            .output()
            .expect("run tmux");
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    // The login shell's prompt comes after the warning; wait for it.
    let start = Instant::now();
    let mut screen = capture();
    while !screen.contains("$ ") && start.elapsed() < Duration::from_secs(15) {
        sleep(Duration::from_millis(100));
        screen = capture();
    }
    sleep(Duration::from_millis(500));
    screen = capture();

    // Client first (tmux hangs it up), then the server.
    let _ = Command::new("tmux")
        .arg("-S")
        .arg(&socket)
        .arg("kill-server")
        .status();
    stop(pid, Duration::from_secs(10));
    let _ = std::fs::remove_dir_all(&sockets);

    eprintln!("[{name}] screen:\n{screen}");
    screen
        .lines()
        .skip_while(|l| !l.starts_with("Mosh: You have"))
        .take_while(|l| !l.trim().is_empty())
        .map(|l| l.trim_end().to_string())
        .collect()
}

#[test]
fn detached_session_is_reported() {
    let Some(up) = mosh_tests::upstream::require() else {
        return;
    };
    let rust = release_dir().join("mosh-server").display().to_string();
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .open("/tmp/mosh-rs-interop.lock")
        .expect("open /tmp/mosh-rs-interop.lock");
    // SAFETY: flock on a descriptor we own; released when `lock` drops.
    assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) }, 0);

    // The detached session. utempter writes its record shortly after start.
    let out = Command::new(&up.server)
        .args([
            "new",
            "-i",
            "127.0.0.1",
            "-p",
            "61400",
            "--",
            "sleep",
            "600",
        ])
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::null())
        .output()
        .expect("run the real mosh-server");
    let detached = Detached {
        pid: detached_pid(&String::from_utf8_lossy(&out.stderr)).expect("detached pid"),
    };
    let entry = format!("mosh [{}]", detached.pid);
    let start = Instant::now();
    loop {
        // Our own reader of the utmp file sees the record.
        let found = mosh_platform::server::getutxent_all()
            .into_iter()
            .any(|e| e.user_process && e.host == entry);
        if found {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "no utmp record {entry:?} from the C++ server (is libutempter0 installed?)"
        );
        sleep(Duration::from_millis(100));
    }

    let mut servers = vec![("cxx", up.server.clone()), ("rust", rust)];
    if let Some(musl) = musl_server() {
        servers.push(("rust-musl", musl));
    }
    let singular = format!("Mosh: You have a detached Mosh session on this server ({entry}).");
    let mut blocks = Vec::new();
    for (i, (name, server)) in servers.iter().enumerate() {
        let block = warning_seen(name, server, 61401 + i as u16);
        // Other detached sessions of this user may exist on the machine;
        // then upstream prints the plural form with one line per session.
        let names_ours = block.first() == Some(&singular)
            || (block
                .first()
                .is_some_and(|l| l.contains("detached Mosh sessions"))
                && block.iter().any(|l| l.trim() == format!("- {entry}")));
        assert!(
            names_ours,
            "[{name}] no warning about {entry}; warning lines: {block:?}"
        );
        blocks.push((name, block));
    }
    for (name, block) in &blocks[1..] {
        assert_eq!(
            block, &blocks[0].1,
            "[{name}] warning differs from the real mosh-server's"
        );
    }
    drop(detached);
    drop(lock);
}

/// Where libutempter installs its helper on the distributions mosh-rs
/// looks at (`mosh_platform::server::utempter_add_record`).
fn utempter_helper_installed() -> bool {
    let triplet = format!("{}-linux-gnu", std::env::consts::ARCH);
    [
        format!("/usr/lib/{triplet}/utempter/utempter"),
        "/usr/libexec/utempter/utempter".to_string(),
        "/usr/lib/utempter/utempter".to_string(),
        "/usr/lib64/utempter/utempter".to_string(),
    ]
    .iter()
    .any(|p| Path::new(p).is_file())
}

/// The host field of the live utmp record whose host ends in `mosh [PID]`.
fn record_of(pid: i32) -> Option<String> {
    let tail = format!("mosh [{pid}]");
    mosh_platform::server::getutxent_all()
        .into_iter()
        .find(|e| e.user_process && e.host.ends_with(&tail))
        .map(|e| e.host)
}

/// The lines of `who` naming `mosh [PID]`.
fn who_lines(pid: i32) -> Vec<String> {
    let out = Command::new("who").output().expect("run who");
    let tail = format!("mosh [{pid}])");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.ends_with(&tail))
        .map(str::to_string)
        .collect()
}

/// Waits up to `limit` for the record of `pid` to have host `want`
/// (None: no record); returns the time it took, or None on timeout.
fn wait_record(pid: i32, want: Option<&str>, limit: Duration) -> Option<Duration> {
    let start = Instant::now();
    loop {
        if record_of(pid).as_deref() == want {
            return Some(start.elapsed());
        }
        if start.elapsed() > limit {
            return None;
        }
        sleep(Duration::from_millis(200));
    }
}

/// SIGTERM, then wait up to `limit` for the process to exit (a server
/// whose client is gone waits for its shutdown to time out). True if it
/// exited; otherwise it is SIGKILLed.
fn stop_gracefully(pid: i32, limit: Duration) -> bool {
    // SAFETY: kill(2) on a pid this test started.
    unsafe { libc::kill(pid, libc::SIGTERM) };
    let start = Instant::now();
    while start.elapsed() < limit {
        if !Path::new(&format!("/proc/{pid}")).exists() {
            return true;
        }
        sleep(Duration::from_millis(100));
    }
    // SAFETY: as above.
    unsafe { libc::kill(pid, libc::SIGKILL) };
    false
}

/// A tmux server holding one `mosh-client` session; killed on drop.
struct Client {
    socket: PathBuf,
}

impl Client {
    /// Attaches the real `mosh-client` to 127.0.0.1:`port` in a tmux pane.
    fn attach(name: &str, key: &str, port: u16) -> Client {
        let socket =
            std::env::temp_dir().join(format!("mosh-rs-utmp-{name}-{}.sock", std::process::id()));
        let status = Command::new("tmux")
            .args(["-f", "/dev/null", "-S"])
            .arg(&socket)
            .args(["new-session", "-d", "-x", "80", "-y", "24"])
            .args([
                "env",
                &format!("MOSH_KEY={key}"),
                "TERM=xterm-256color",
                "LANG=C.UTF-8",
                &mosh_tests::upstream::get().client,
                "127.0.0.1",
                &port.to_string(),
            ])
            .status()
            .expect("run tmux");
        assert!(status.success(), "tmux new-session failed");
        Client { socket }
    }

    /// SIGKILL to the client, as when a laptop dies: no shutdown packets.
    /// The pane's process is the client (`env` execs it).
    fn kill(&self) {
        let pane = Command::new("tmux")
            .arg("-S")
            .arg(&self.socket)
            .args(["list-panes", "-F", "#{pane_pid}"])
            .output()
            .expect("run tmux");
        if let Ok(pid) = String::from_utf8_lossy(&pane.stdout).trim().parse::<i32>() {
            // SAFETY: kill(2) on the client this test started.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.kill();
        let _ = Command::new("tmux")
            .arg("-S")
            .arg(&self.socket)
            .arg("kill-server")
            .status();
    }
}

#[test]
fn utmp_records_match_upstream() {
    let Some(up) = mosh_tests::upstream::require() else {
        return;
    };
    if !utempter_helper_installed() {
        println!("SKIPPED: libutempter's helper is not installed (apt install libutempter0)");
        return;
    }
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .open("/tmp/mosh-rs-interop.lock")
        .expect("open /tmp/mosh-rs-interop.lock");
    // SAFETY: flock on a descriptor we own; released when `lock` drops.
    assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) }, 0);

    let mut servers = vec![
        ("cxx", up.server.clone()),
        (
            "rust",
            release_dir().join("mosh-server").display().to_string(),
        ),
    ];
    if let Some(musl) = musl_server() {
        servers.push(("rust-musl", musl));
    }

    // Start every server, detached: `mosh [PID]`.
    let mut sessions = Vec::new();
    for (i, (name, server)) in servers.iter().enumerate() {
        let port = 61404 + i as u16;
        let out = Command::new(server)
            .args(["new", "-i", "127.0.0.1", "-p", &port.to_string()])
            .args(["--", "sleep", "600"])
            .env("LANG", "C.UTF-8")
            .stdin(Stdio::null())
            .output()
            .expect("run mosh-server");
        let err = String::from_utf8_lossy(&out.stderr);
        let text = String::from_utf8_lossy(&out.stdout);
        let pid = detached_pid(&err).unwrap_or_else(|| panic!("[{name}] no pid: {err}"));
        let key = connect_key(&text).unwrap_or_else(|| panic!("[{name}] no MOSH CONNECT: {text}"));
        sessions.push((*name, Detached { pid }, key, port));
    }
    for (name, d, _, _) in &sessions {
        let entry = format!("mosh [{}]", d.pid);
        assert!(
            wait_record(d.pid, Some(&entry), Duration::from_secs(10)).is_some(),
            "[{name}] no utmp record {entry:?} before a client attached; record: {:?}",
            record_of(d.pid)
        );
        eprintln!("[{name}] detached: who: {:?}", who_lines(d.pid));
    }

    // Attach a client: `127.0.0.1 via mosh [PID]`.
    let clients: Vec<Client> = sessions
        .iter()
        .map(|(name, _, key, port)| Client::attach(name, key, *port))
        .collect();
    for (name, d, _, _) in &sessions {
        let entry = format!("127.0.0.1 via mosh [{}]", d.pid);
        assert!(
            wait_record(d.pid, Some(&entry), Duration::from_secs(15)).is_some(),
            "[{name}] no utmp record {entry:?} with a client attached; record: {:?}",
            record_of(d.pid)
        );
        let who = who_lines(d.pid);
        eprintln!("[{name}] attached: who: {who:?}");
        assert!(
            who.iter().any(|l| l.ends_with(&format!("({entry})"))),
            "[{name}] who does not show ({entry}): {who:?}"
        );
    }

    // Kill the clients: after 30 s without the client, `mosh [PID]` again.
    for c in &clients {
        c.kill();
    }
    let killed = Instant::now();
    for (name, d, _, _) in &sessions {
        let entry = format!("mosh [{}]", d.pid);
        let back = wait_record(d.pid, Some(&entry), Duration::from_secs(90));
        eprintln!(
            "[{name}] back to {entry:?} {:.1} s after the client was killed",
            killed.elapsed().as_secs_f64()
        );
        assert!(
            back.is_some(),
            "[{name}] record not back to {entry:?} 90 s after the client died; record: {:?}",
            record_of(d.pid)
        );
    }
    drop(clients);

    // A new login warns about every one of them, the same from each server.
    let mut blocks = Vec::new();
    for (i, (name, server)) in servers.iter().enumerate() {
        let block = warning_seen(&format!("{name}-login"), server, 61407 + i as u16);
        for (_, d, _, _) in &sessions {
            assert!(
                block
                    .iter()
                    .any(|l| l.trim() == format!("- mosh [{}]", d.pid)),
                "[{name}] login warning does not name mosh [{}]: {block:?}",
                d.pid
            );
        }
        blocks.push((name, block));
    }
    for (name, block) in &blocks[1..] {
        assert_eq!(
            block, &blocks[0].1,
            "[{name}] warning differs from the real mosh-server's"
        );
    }

    // Stop the servers: the records are gone.
    for (name, d, _, _) in &sessions {
        assert!(
            stop_gracefully(d.pid, Duration::from_secs(60)),
            "[{name}] server did not exit within 60 s of SIGTERM"
        );
        assert_eq!(record_of(d.pid), None, "[{name}] record left after exit");
        assert_eq!(
            who_lines(d.pid),
            Vec::<String>::new(),
            "[{name}] who still shows it"
        );
        eprintln!("[{name}] exited: no record, who shows nothing");
    }
    drop(sessions);
    drop(lock);
}

/// The static musl `mosh-server` from `scripts/build-release.sh`, when it
/// exists and is not older than the glibc release build. A musl binary left
/// over from an older checkout would test old code, so it is skipped with a
/// message instead.
fn musl_server() -> Option<String> {
    let musl = root().join(format!(
        "target/{}-unknown-linux-musl/release/mosh-server",
        std::env::consts::ARCH
    ));
    let glibc = release_dir().join("mosh-server");
    let modified = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    match (modified(&musl), modified(&glibc)) {
        (None, _) => {
            eprintln!(
                "{} not built (scripts/build-release.sh); the static build is not checked",
                musl.display()
            );
            None
        }
        (Some(m), Some(g)) if m < g => {
            eprintln!(
                "{} is older than {}; rebuild it with scripts/build-release.sh; the static build is not checked",
                musl.display(),
                glibc.display()
            );
            None
        }
        _ => Some(musl.display().to_string()),
    }
}
