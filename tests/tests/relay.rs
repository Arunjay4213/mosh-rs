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
//
// End-to-end test of a session on a network that blocks UDP: our launcher,
// client and `mosh-server relay` over `ssh 127.0.0.1`, in a tmux pane, with
// `udp-impair` as the network between the client and the session's UDP port.
// The session itself runs the real mosh 1.4.0 `mosh-server` where there is
// one, because the relay must work with a server that knows nothing of it.
//
// Needs `ssh -o BatchMode=yes 127.0.0.1 true` to succeed. UDP ports
// 62110-62119.

#![cfg(unix)]

use std::net::UdpSocket;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The session's port, and the one the client is told: udp-impair's.
const SESSION: u16 = 62110;
const NETWORK: u16 = 62111;
const CONTROL: u16 = 62112;

/// Sized for a loaded shared runner; each step takes at most 25 s when idle
/// (UDP is probed every 10 s and then tried for 10 s).
const STEP: Duration = Duration::from_secs(90);

fn release_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let status = Command::new(env!("CARGO"))
            .args(["build", "--release", "-p", "mosh", "-p", "mosh-tools"])
            .args(["--bin", "mosh", "--bin", "mosh-client"])
            .args(["--bin", "mosh-server", "--bin", "udp-impair"])
            .current_dir(&root)
            .status()
            .expect("run cargo build");
        assert!(status.success(), "cargo build failed");
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("target"));
        target
            .join("release")
            .canonicalize()
            .expect("target/release")
    })
    .clone()
}

/// The network: UDP is blocked at loss 1 and open at loss 0.
struct Network(Child);

impl Network {
    fn blocked() -> Network {
        let at = |port: u16| format!("127.0.0.1:{port}");
        let child = Command::new(release_dir().join("udp-impair"))
            .args(["--listen", &at(NETWORK), "--target", &at(SESSION)])
            .args(["--control", &at(CONTROL), "--loss", "1.0"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("run udp-impair");
        Network(child)
    }

    fn set_loss(&self, loss: &str) {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(STEP)).unwrap();
        socket
            .send_to(format!("loss {loss}").as_bytes(), ("127.0.0.1", CONTROL))
            .unwrap();
        socket.recv(&mut [0; 64]).expect("udp-impair's reply");
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Tmux(PathBuf);

impl Tmux {
    fn start(directory: &Path, command: &str) -> Tmux {
        let t = Tmux(directory.join("tmux.sock"));
        t.run(&[
            "-f",
            "/dev/null",
            "new-session",
            "-d",
            "-x",
            "100",
            "-y",
            "24",
            command,
        ]);
        t
    }

    fn run(&self, args: &[&str]) -> String {
        let out = Command::new("tmux")
            .arg("-S")
            .arg(&self.0)
            .args(args)
            .output()
            .expect("run tmux");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Waits for a line that is `needle`.
    fn wait_for(&self, needle: &str) {
        let deadline = Instant::now() + STEP;
        loop {
            let screen = self.run(&["capture-pane", "-p"]);
            if screen.lines().any(|l| l.trim_end() == needle) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {needle:?}; screen:\n{screen}"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The session answers: the remote shell computes the sum.
    fn check_session(&self, n: u32) {
        self.run(&["send-keys", &format!("echo $(({n}+1000))"), "Enter"]);
        self.wait_for(&(n + 1000).to_string());
    }
}

impl Drop for Tmux {
    fn drop(&mut self) {
        self.run(&["kill-server"]);
    }
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + STEP;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The ssh children that run this test's relay: `server` is a path that only
/// this run of the test has, so no other ssh on the machine matches.
fn relay_pids(server: &Path) -> Vec<String> {
    let out = Command::new("pgrep")
        .args(["-f", &format!("^ssh .*{} relay -p", server.display())])
        .output()
        .expect("run pgrep");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn session_survives_blocked_udp() {
    let ssh = Command::new("ssh")
        .args(["-o", "BatchMode=yes", "127.0.0.1", "true"])
        .stdin(Stdio::null())
        .status();
    assert!(
        ssh.is_ok_and(|s| s.success()),
        "`ssh -o BatchMode=yes 127.0.0.1 true` failed; authorize your key first"
    );
    let bin = release_dir();
    let ours = bin.join("mosh-server").display().to_string();
    let session_server = mosh_tests::upstream::require().map_or(&ours, |up| &up.server);

    let directory = std::env::temp_dir().join(format!("mosh-relay-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    /* the client must send to the network's port, and the relay to the
    session's */
    let server = directory.join("server");
    std::fs::write(
        &server,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = relay ]; then exec {ours} relay -p {SESSION}; fi\n\
             {session_server} \"$@\" | sed 's/CONNECT {SESSION}/CONNECT {NETWORK}/'\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).unwrap();

    mosh_tests::udp::kill_listener(SESSION);
    let network = Network::blocked();
    let tmux = Tmux::start(
        &directory,
        &format!(
            "TERM=xterm-256color LANG=C.UTF-8 {}/mosh --server={} -p {SESSION} 127.0.0.1 -- env PS1='$ ' sh; echo EXIT=$?; sleep 60",
            bin.display(),
            server.display()
        ),
    );

    /* blocked from the start */
    tmux.wait_for("$");
    tmux.check_session(1);
    assert_eq!(
        relay_pids(&server).len(),
        1,
        "the session does not run over ssh"
    );

    /* ssh dies */
    let before = relay_pids(&server);
    Command::new("kill")
        .arg("-9")
        .args(&before)
        .status()
        .unwrap();
    tmux.check_session(2);
    assert_ne!(relay_pids(&server), before, "ssh was not started again");

    /* UDP comes back: ssh is stopped, and the session goes on without it */
    network.set_loss("0");
    wait("ssh to be stopped", || relay_pids(&server).is_empty());
    tmux.check_session(3);

    /* no key is lost, doubled or reordered while UDP comes and goes: the
    remote file is the witness, not the screen */
    let received = directory.join("received");
    tmux.run(&[
        "send-keys",
        &format!("cat > {}", received.display()),
        "Enter",
    ]);
    let mut typed = String::new();
    for (i, loss) in ["1", "0", "1", "0", "1", "0"].iter().enumerate() {
        network.set_loss(loss);
        /* 2 to 7 s, so that the changes meet different path states */
        for key in 0..20 * (i + 2) {
            let key = char::from(b'a' + (key % 26) as u8).to_string();
            tmux.run(&["send-keys", &key]);
            typed.push_str(&key);
            std::thread::sleep(Duration::from_millis(50));
        }
        tmux.run(&["send-keys", "Enter"]);
        typed.push('\n');
    }
    tmux.run(&["send-keys", "C-d"]);
    tmux.wait_for("$");
    tmux.check_session(5);
    assert_eq!(std::fs::read_to_string(&received).unwrap(), typed);

    /* and is blocked again */
    wait("ssh to be stopped", || relay_pids(&server).is_empty());
    network.set_loss("1");
    tmux.check_session(4);
    assert_eq!(
        relay_pids(&server).len(),
        1,
        "the session does not run over ssh"
    );

    /* a clean end leaves nothing behind */
    tmux.run(&["send-keys", "exit", "Enter"]);
    tmux.wait_for("EXIT=0");
    wait("ssh and the server to end", || {
        relay_pids(&server).is_empty() && mosh_tests::udp::listener_pid(SESSION).is_none()
    });
    let _ = std::fs::remove_dir_all(&directory);
}

/// Linux: the relay refuses a port that no mosh session of the user holds.
#[test]
#[cfg(target_os = "linux")]
fn relay_refuses_other_udp_ports() {
    /* this process is not called mosh */
    let other = UdpSocket::bind("127.0.0.1:62115").unwrap();
    let out = Command::new(release_dir().join("mosh-server"))
        .args(["relay", "-p", "62115"])
        .stdin(Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    drop(other);
}
