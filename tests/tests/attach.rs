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
// Ported from: (new; no upstream equivalent)
//
// End-to-end tests of attaching to a running session (PLAN.md 13.1), each
// client in its own tmux and every attach over `ssh localhost`, with the
// real mosh 1.4.0 (launcher and client) and with ours. A user would notice
// each of these: a session that is not the same after an attach, an old
// client that hangs or can still type, and a list that is wrong.
//
// Needs `ssh -o BatchMode=yes localhost true` to succeed.
// UDP ports 62000-62099.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Sized for a loaded CI runner, as in server_e2e.rs.
const TIMEOUT: Duration = Duration::from_secs(60);

fn release_dir() -> &'static PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let status = Command::new(env!("CARGO"))
            .args(["build", "--release", "-p", "mosh", "-p", "mosh-tools"])
            .args(["--bin", "mosh", "--bin", "mosh-client"])
            .args(["--bin", "mosh-server", "--bin", "udp-impair"])
            .current_dir(&root)
            .status()
            .expect("run cargo build");
        assert!(status.success(), "cargo build of mosh failed");
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("target"));
        std::fs::canonicalize(target.join("release")).expect("target/release")
    })
}

/// Which launcher and client.
#[derive(Clone, Copy, Debug)]
enum Peer {
    Stock,
    Ours,
}

/// The sessions of one test, in a socket directory of their own.
struct Host {
    dir: PathBuf,
    ports: u16,
}

impl Host {
    /// Uses the ten UDP ports from `ports`.
    fn new(name: &str, ports: u16) -> Host {
        let dir = std::env::temp_dir().join(format!("mosh-rs-at-{name}-{}", std::process::id()));
        Host { dir, ports }
    }

    /// The server as `--server` takes it. A session that a failed test
    /// leaves behind ends by itself.
    fn server(&self) -> String {
        format!(
            "env MOSH_SERVER_NETWORK_TMOUT=300 MOSH_SERVER_SOCKET_DIR={} {}/mosh-server",
            self.dir.display(),
            release_dir().display()
        )
    }

    /// Runs `mosh-server ARGS` on the host.
    fn run(&self, args: &str) -> String {
        let out = Command::new("sh")
            .args(["-c", &format!("{} {args} 2>&1", self.server())])
            .output()
            .expect("run sh");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn start(&self, peer: Peer, size: (u16, u16), command: &str) -> Pane {
        self.pane(peer, "", "", size, &format!("localhost -- {command}"))
    }

    fn attach(&self, peer: Peer, session: &str, size: (u16, u16)) -> Pane {
        match peer {
            // all a stock launcher needs is another --server
            Peer::Stock => self.pane(peer, &format!(" attach {session}"), "", size, "localhost"),
            Peer::Ours => self.pane(peer, "", "--attach", size, &format!("localhost {session}")),
        }
    }

    /// Our mosh with the UDP port or range `ports` and the arguments `rest`,
    /// for a host that is named by any address of this machine.
    fn by_address(&self, ports: &str, rest: &str) -> Pane {
        let mosh = release_dir().join("mosh");
        let ssh = "ssh -oStrictHostKeyChecking=no -oUserKnownHostsFile=/dev/null \
                   -oLogLevel=ERROR";
        Pane::new(
            (100, 24),
            &format!(
                "{} --ssh='{ssh}' --server='{}' -p {ports} {rest}",
                mosh.display(),
                self.server()
            ),
        )
    }

    fn pane(&self, peer: Peer, server: &str, opts: &str, size: (u16, u16), rest: &str) -> Pane {
        let mosh = match peer {
            Peer::Stock => mosh_tests::upstream::get().mosh.clone(),
            Peer::Ours => format!("{}/mosh", release_dir().display()),
        };
        Pane::new(
            size,
            &format!(
                "{mosh} --server='{}{server}' -p {}:{} {opts} {rest}",
                self.server(),
                self.ports,
                self.ports + 9
            ),
        )
    }

    /// The process of a session, found through its socket.
    fn server_pid(&self, session: u32) -> i32 {
        let out = Command::new("fuser")
            .arg(self.dir.join(session.to_string()))
            .output()
            .expect("run fuser");
        let pid = String::from_utf8_lossy(&out.stdout);
        pid.trim().parse().expect("the pid of the session")
    }

    /// `mosh --ls` until `test` accepts it.
    fn wait_ls(&self, what: &str, test: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let out = Command::new(release_dir().join("mosh"))
                .args(["--ls", &format!("--server={}", self.server()), "localhost"])
                .output()
                .expect("run mosh --ls");
            let out = String::from_utf8_lossy(&out.stdout).into_owned();
            if test(&out) {
                return out;
            }
            assert!(Instant::now() < deadline, "ls never showed {what}:\n{out}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // What a failed test leaves would hold the ports of the next run.
        let list = self.run("ls");
        for id in list.lines().filter_map(|l| l.split(' ').next()) {
            if id.parse::<u32>().is_ok() {
                self.run(&format!(
                    "kill {id} < /dev/null; echo y | {} kill {id}",
                    self.server()
                ));
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A terminal (tmux) that runs one command, then prints `MOSH_EXIT=status`.
struct Pane {
    socket: PathBuf,
}

impl Pane {
    fn new((cols, rows): (u16, u16), command: &str) -> Pane {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let socket =
            std::env::temp_dir().join(format!("mosh-rs-at-{}-{n}.sock", std::process::id()));
        let status = Command::new("tmux")
            .args(["-f", "/dev/null", "-S"])
            .arg(&socket)
            .args(["new-session", "-d", "-x", &cols.to_string()])
            .args(["-y", &rows.to_string()])
            .arg(format!(
                "export TERM=xterm-256color; {command}; echo MOSH_EXIT=$?; sleep 600"
            ))
            // tmux keeps what the client copies, as a terminal does
            .args([";", "set", "-s", "set-clipboard", "on"])
            .status()
            .expect("run tmux");
        assert!(status.success(), "tmux new-session failed");
        Pane { socket }
    }

    fn tmux(&self, args: &[&str]) -> String {
        let out = Command::new("tmux")
            .arg("-S")
            .arg(&self.socket)
            .args(args)
            .output()
            .expect("run tmux");
        assert!(out.status.success(), "tmux {args:?} failed");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn keys(&self, keys: &[&str]) {
        self.tmux(&[&["send-keys"], keys].concat());
    }

    /// Every cell with its attributes, the cursor, the title and the modes
    /// a program can set in the terminal.
    fn snapshot(&self) -> String {
        self.tmux(&["capture-pane", "-e", "-p"])
            + &self.tmux(&[
                "display",
                "-p",
                "cursor #{cursor_x},#{cursor_y} shown=#{cursor_flag} title=#{pane_title} \
                 alternate=#{alternate_on} mouse=#{mouse_standard_flag}#{mouse_button_flag}\
                 #{mouse_all_flag}#{mouse_sgr_flag}#{mouse_utf8_flag}",
            ])
    }

    fn wait(&self, what: &str, test: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let screen = self.tmux(&["capture-pane", "-p"]);
            if test(&screen) {
                return screen;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}; screen:\n{screen}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn wait_for(&self, text: &str) -> String {
        self.wait(text, |s| s.contains(text))
    }

    fn wait_line(&self, line: &str) -> String {
        self.wait(line, |s| s.lines().any(|l| l == line))
    }

    fn wait_exit(&self) -> String {
        // Not at the start of a line when the client was killed.
        self.wait("the client's exit", |s| {
            s.split("MOSH_EXIT=")
                .skip(1)
                .any(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        })
    }

    fn client_pid(&self) -> i32 {
        let shell = self.tmux(&["display", "-p", "#{pane_pid}"]);
        // The launcher became the client with exec, so it is the shell's child.
        let out = Command::new("pgrep")
            .args(["-P", shell.trim()])
            .output()
            .expect("run pgrep");
        let pid = String::from_utf8_lossy(&out.stdout);
        pid.trim().parse().expect("one client")
    }

    /// Waits until the launcher has become the client.
    fn wait_client(&self) {
        wait_until("the client to start", || {
            let name = |pid: &str| std::fs::read_to_string(format!("/proc/{}/comm", pid.trim()));
            let shell = self.tmux(&["display", "-p", "#{pane_pid}"]);
            let out = Command::new("pgrep")
                .args(["-P", shell.trim()])
                .output()
                .expect("run pgrep");
            let pid = String::from_utf8_lossy(&out.stdout).into_owned();
            name(&pid).is_ok_and(|n| n.starts_with("mosh-client"))
        });
    }

    fn signal_client(&self, signal: libc::c_int) {
        signal_process(self.client_pid(), signal);
    }

    /// Closes the window: the client gets SIGHUP and its terminal is gone.
    fn close_window(self) {
        let client = self.client_pid();
        drop(self);
        wait_until("the client to go", || !runs(client));
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = Command::new("tmux")
            .arg("-S")
            .arg(&self.socket)
            .arg("kill-server")
            .status();
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// The network between a client and the port `to`: udp-impair, which the
/// client is sent to by `server`, the command that attaches.
struct Network {
    child: std::process::Child,
    control: u16,
    server: PathBuf,
}

impl Network {
    /// Uses the UDP ports `to`, `to + 1` and `to + 2`.
    fn new(host: &Host, to: u16) -> Network {
        let (listen, control) = (to + 1, to + 2);
        let at = |port: u16| format!("127.0.0.1:{port}");
        let child = Command::new(release_dir().join("udp-impair"))
            .args(["--listen", &at(listen), "--target", &at(to)])
            .args(["--control", &at(control)])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("run udp-impair");
        let server = host.dir.with_extension("server");
        let script = format!(
            "#!/bin/sh\n{} \"$@\" 2>/dev/null | sed 's/CONNECT {to}/CONNECT {listen}/'\n",
            host.server()
        );
        std::fs::write(&server, script).expect("write the server command");
        std::fs::set_permissions(&server, PermissionsExt::from_mode(0o755)).expect("chmod");
        Network {
            child,
            control,
            server,
        }
    }

    fn set(&self, what: &str) {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
        socket
            .set_read_timeout(Some(Duration::from_millis(200)))
            .expect("timeout");
        // Until it listens, the datagram is refused.
        wait_until("udp-impair", || {
            let sent = socket.send_to(what.as_bytes(), ("127.0.0.1", self.control));
            sent.is_ok() && socket.recv(&mut [0; 64]).is_ok()
        });
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.server);
    }
}

fn signal_process(pid: i32, signal: libc::c_int) {
    // SAFETY: a signal to a process that this test started.
    assert_eq!(0, unsafe { libc::kill(pid, signal) });
}

fn runs(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn wait_until(what: &str, test: impl Fn() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !test() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A program that leaves its pid in a file, then shows what it gets.
struct Program {
    pid_file: PathBuf,
}

impl Program {
    fn new(name: &str) -> Program {
        let name = format!("mosh-rs-at-{name}-{}.pid", std::process::id());
        let pid_file = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&pid_file);
        Program { pid_file }
    }

    fn command(&self) -> String {
        let file = self.pid_file.display();
        format!("sh -c 'echo $$ > {file}; echo ready; exec cat'")
    }

    fn pid(&self) -> i32 {
        let text = std::fs::read_to_string(&self.pid_file).expect("the pid file");
        text.trim().parse().expect("a pid")
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.pid_file);
    }
}

/// Waits until both terminals are the same in every cell and mode.
fn assert_same(what: &str, moved: &Pane, reference: &Pane) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let (a, b) = (moved.snapshot(), reference.snapshot());
        if a == b {
            println!(
                "{what}: same, {} bytes; {}",
                a.len(),
                a.lines().last().unwrap_or("")
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what}: the moved session differs.\n--- moved\n{a}\n--- never interrupted\n{b}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Vim, with colors, wide characters, a title and the mouse on, is moved
/// from client to client by kill -9 and attach, and always equals a second
/// vim that got the same keys through one client.
#[test]
fn vim_survives_its_clients() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let file = std::env::temp_dir().join(format!("mosh-rs-at-{}.c", std::process::id()));
    let text: String = (1..=200)
        .map(|n| format!("int line{n} = {n}; /* \u{e9} \u{6f22}\u{5b57} */\n"))
        .collect();
    std::fs::write(&file, text).expect("write the file");
    let vim = format!(
        "vim -n -u NONE \"+set nocp mouse=a title number ttimeoutlen=50\" \"+syntax on\" +90 {}",
        file.display()
    );
    let (one, two) = (Host::new("vim", 62000), Host::new("vimref", 62010));
    let size = (100, 30);
    let mut moved = one.start(Peer::Stock, size, &vim);
    let reference = two.start(Peer::Stock, size, &vim);
    let both = |moved: &Pane, keys: &[&str]| {
        moved.keys(keys);
        reference.keys(keys);
    };
    moved.wait_for("line90");
    reference.wait_for("line90");
    both(&moved, &["O", "typed in the first client", "Escape"]);
    assert_same("before", &moved, &reference);

    for (n, peer) in [Peer::Stock, Peer::Ours, Peer::Stock]
        .into_iter()
        .enumerate()
    {
        moved.signal_client(libc::SIGKILL);
        moved.wait_exit();
        moved = one.attach(peer, "", size);
        moved.wait_for("line90");
        assert_same(&format!("attach {n} with {peer:?}"), &moved, &reference);
        both(&moved, &["o", &format!("typed after attach {n}"), "Escape"]);
        both(&moved, &["C-f"]);
        both(&moved, &["C-b"]);
        moved.wait_for(&format!("typed after attach {n}"));
        assert_same(&format!("typing after attach {n}"), &moved, &reference);
    }

    // Another size: the program is told, and draws what it draws in a
    // window that was resized without any attach.
    moved.signal_client(libc::SIGKILL);
    moved = one.attach(Peer::Ours, "1", (72, 20));
    reference.tmux(&["resize-window", "-x", "72", "-y", "20"]);
    moved.wait_for("typed after attach 2");
    assert_same("attach with another size", &moved, &reference);

    both(&moved, &[":q!", "Enter"]);
    assert!(moved.wait_exit().contains("[mosh is exiting.]"));
    one.wait_ls("an empty list", |s| s.contains("No mosh sessions"));
    let _ = std::fs::remove_file(&file);
}

/// A command keeps running while nobody is attached, and its output ends up
/// the same. Modes without a tmux flag are checked by what they do.
#[test]
fn command_runs_on_while_detached() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("cmd", 62020);
    let script = "printf \"\\033]0;my title\\007\\033[?2004h\"; stty -echo; \
         for i in $(seq 1 40); do echo tick $i; sleep 0.1; done; echo done; exec cat -v";
    let first = host.start(Peer::Ours, (80, 24), &format!("sh -c '{script}'"));
    first.wait_for("tick 5");
    first.signal_client(libc::SIGKILL);
    std::thread::sleep(Duration::from_secs(5));
    let second = host.attach(Peer::Stock, "", (80, 24));
    let screen = second.wait_for("done");
    let ticks: Vec<&str> = screen.lines().filter(|l| l.starts_with("tick")).collect();
    let expected: Vec<String> = (19..=40).map(|i| format!("tick {i}")).collect();
    assert_eq!(expected, ticks, "the screen after the command ended");
    assert!(second.snapshot().contains("title=[mosh] my title"));
    // tmux adds the brackets only if the program's mode reached it.
    second.tmux(&["set-buffer", "pasted"]);
    second.tmux(&["paste-buffer", "-p"]);
    second.keys(&["Enter"]);
    second.wait_for("^[[200~pasted^[[201~");
    second.keys(&["C-d"]);
    second.wait_exit();
}

/// The old client is asleep during the attach, wakes up with typed input
/// and the old key, and is told to go; what it types reaches nobody.
#[test]
fn replaced_client_is_told_and_cannot_type() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("old", 62030);
    let mut current = host.start(Peer::Ours, (80, 24), "bash --norc");
    current.wait_for("$");
    for (peer, message) in [
        (
            Peer::Stock,
            "now open in another terminal.] To bring it back: ",
        ),
        (Peer::Ours, ""),
    ] {
        let old = current;
        old.signal_client(libc::SIGSTOP);
        current = host.attach(peer, "", (80, 24));
        current.wait_for("$");
        current.keys(&["echo from-the-new", "Enter"]);
        current.wait("the output", |s| s.lines().any(|l| l == "from-the-new"));
        old.keys(&["echo from-the-old", "Enter"]);
        old.signal_client(libc::SIGCONT);
        let end = old.wait_exit();
        println!("old client:\n{}", end.trim_end());
        assert!(end.contains(message) && end.contains("[mosh is exiting.]"));
        assert!(end.contains("MOSH_EXIT=0"), "{end}");
        current.keys(&["echo still-here", "Enter"]);
        let screen = current.wait("the output", |s| s.lines().any(|l| l == "still-here"));
        assert!(!screen.contains("from-the-old"), "{screen}");
    }
    current.keys(&["exit", "Enter"]);
    current.wait_exit();
}

/// `ls`, numbers, the default session, and the errors.
#[test]
fn list_and_choose() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("list", 62040);
    assert!(host.run("attach").contains("no mosh session is running"));
    // A title that tries to reverse the rest of its line in the list.
    let program = |n: u8| {
        format!("sh -c 'printf \"\\033]0;title{n} \\342\\200\\256x\\007ready{n}\\n\"; exec cat'")
    };
    let one = host.start(Peer::Stock, (80, 24), &program(1));
    one.wait_for("ready1");
    let two = host.start(Peer::Ours, (90, 25), &program(2));
    two.wait_for("ready2");
    let list = host.wait_ls("both", |s| s.contains("title2 x"));
    println!("{list}");
    let rows: Vec<Vec<&str>> = list
        .lines()
        .map(|l| l.split_whitespace().collect())
        .collect();
    assert_eq!(
        rows[0],
        ["SESSION", "STATE", "SIZE", "STARTED", "ACTIVE", "TITLE"]
    );
    assert_eq!(rows[1][..3], ["1", "attached", "80x24"]);
    assert_eq!(rows[2][..3], ["2", "attached", "90x25"]);
    assert!(!list.contains('\u{202e}'));

    let error = host.run("attach 7");
    assert!(
        error.contains("there is no session 7 (running: 1, 2)"),
        "{error}"
    );
    let error = host.run("attach ../1");
    assert!(error.contains("there is no session ../1"), "{error}");
    let error = host.run("attach 1 new -s -- top");
    assert!(error.contains("attach takes no command"), "{error}");

    // The default is the session typed into last, not the newest.
    one.keys(&["hello", "Enter"]);
    one.wait_for("hello");
    let three = host.attach(Peer::Ours, "", (80, 24));
    three.wait_for("ready1");
    one.wait_exit();

    // A killed session leaves a socket behind; the next look removes it.
    two.keys(&["C-d"]);
    two.wait_exit();
    let list = host.wait_ls("one session", |s| !s.contains("title2"));
    assert!(list.contains("title1"), "{list}");
    signal_process(host.server_pid(1), libc::SIGKILL);
    host.wait_ls("no session", |s| s.contains("No mosh sessions"));
    assert!(
        !host.dir.join("1").exists(),
        "the dead socket is still there"
    );
}

/// A socket directory that somebody else could use is refused, and the
/// session starts all the same.
#[test]
fn unsafe_directory_is_refused() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("dir", 62050);
    let elsewhere = std::env::temp_dir().join(format!("mosh-rs-at-else-{}", std::process::id()));
    std::fs::create_dir(&elsewhere).expect("mkdir");
    std::fs::set_permissions(&elsewhere, PermissionsExt::from_mode(0o700)).expect("chmod");

    std::os::unix::fs::symlink(&elsewhere, &host.dir).expect("symlink");
    let refused = host.run("ls");
    assert!(refused.contains("is not a directory of yours"), "{refused}");
    let pane = host.start(Peer::Stock, (80, 24), "sh -c 'echo ready; exec cat'");
    pane.wait_for("ready");
    let entries = std::fs::read_dir(&elsewhere).expect("read_dir").count();
    assert_eq!(0, entries, "something was made behind the symlink");
    pane.keys(&["C-d"]);
    let end = pane.wait_exit();
    assert!(end.contains("cannot be listed or attached to"), "{end}");

    std::fs::remove_file(&host.dir).expect("remove the symlink");
    std::fs::rename(&elsewhere, &host.dir).expect("rename");
    assert!(host.run("ls").contains("No mosh sessions"));
    std::fs::set_permissions(&host.dir, PermissionsExt::from_mode(0o755)).expect("chmod");
    let refused = host.run("ls");
    assert!(refused.contains("is open to other users"), "{refused}");
}

/// Closing the window, the detach key and SIGTERM leave the session running
/// with everything that was typed; the command the client prints comes back
/// to it, also on a single fixed port; and `Ctrl-^ .` still ends it. A stock
/// client that is closed ends the session, as always.
#[test]
fn leaving_keeps_the_session() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("leave", 62060);
    let program = Program::new("leave");
    let one_port = |rest: &str| {
        let mosh = release_dir().join("mosh");
        let server = host.server();
        Pane::new(
            (200, 24),
            &format!("{} --server='{server}' -p 62060 {rest}", mosh.display()),
        )
    };
    let first = one_port(&format!("localhost -- {}", program.command()));
    first.wait_line("ready");
    first.keys(&["C-^"]);
    first.wait_for("\"d\" detaches, \".\" ends the session, \"^\" types Ctrl-^");
    first.keys(&["d"]);
    let end = first.wait_exit();
    println!("{}", end.trim_end());
    assert!(end.contains("MOSH_EXIT=0") && !end.contains("cleanly"));
    let command = end
        .split("To come back: ")
        .nth(1)
        .and_then(|rest| rest.split("\nMOSH_EXIT").next())
        .expect("the command to come back")
        .replace('\n', "");
    host.wait_ls("the session at once as detached", |s| {
        s.contains("detached")
    });

    let back = Pane::new((200, 24), &command);
    back.wait_for("ready");
    back.keys(&["typed, then closed", "Enter"]);
    back.close_window();
    let back = one_port("--attach localhost");
    back.wait("both copies of the line", |s| {
        s.matches("typed, then closed").count() == 2
    });
    back.signal_client(libc::SIGTERM);
    assert!(back.wait_exit().contains("[mosh is detached.]"));
    let back = one_port("--attach localhost 1");
    back.wait_for("typed, then closed");
    assert!(runs(program.pid()));
    back.keys(&["C-^", "."]);
    assert!(back.wait_exit().contains("[mosh is exiting.]"));
    wait_until("the program to end", || !runs(program.pid()));

    let stock = host.start(Peer::Stock, (80, 24), &program.command());
    stock.wait_for("ready");
    stock.close_window();
    wait_until("the program to end", || !runs(program.pid()));
}

/// A stock server has no way back to a session, so there the detach key says
/// so and closing the window ends the session as before.
#[test]
fn nothing_is_left_on_a_stock_server() {
    let Some(up) = mosh_tests::upstream::require() else {
        return;
    };
    let program = Program::new("stock");
    let pane = Pane::new(
        (80, 24),
        &format!(
            "{}/mosh --server={} -p 62070:62079 localhost -- {}",
            release_dir().display(),
            up.server,
            program.command()
        ),
    );
    pane.wait_for("ready");
    pane.keys(&["C-^", "d"]);
    pane.wait_for("Cannot detach: this server has no way back to a session.");
    pane.keys(&["still here", "Enter"]);
    pane.wait_for("still here");
    assert!(
        !pane.snapshot().contains("^^"),
        "the key reached the program"
    );
    pane.close_window();
    wait_until("the program to end", || !runs(program.pid()));
}

/// The server cannot be reached when the user leaves: the client goes after
/// a moment and says what it does not know, and the session is still there.
#[test]
fn leaving_without_a_network() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("offline", 62080);
    let program = Program::new("offline");
    let mut pane = host.start(Peer::Ours, (100, 24), &program.command());
    pane.wait_for("ready");
    // As good as no network: the server answers nothing.
    let server = host.server_pid(1);
    signal_process(server, libc::SIGSTOP);
    pane.keys(&["C-^", "d"]);
    let end = pane.wait_exit();
    println!("{}", end.trim_end());
    assert!(end.contains("The server did not answer") && end.contains("MOSH_EXIT=0"));
    signal_process(server, libc::SIGCONT);

    pane = host.attach(Peer::Ours, "", (100, 24));
    pane.wait_for("ready");
    signal_process(server, libc::SIGSTOP);
    let closed = Instant::now();
    pane.close_window();
    assert!(
        closed.elapsed() > Duration::from_secs(2),
        "the client did not try to reach the server again"
    );
    signal_process(server, libc::SIGCONT);
    pane = host.attach(Peer::Ours, "", (100, 24));
    pane.wait_for("ready");
    assert!(runs(program.pid()));
}

/// A new login shell says how many sessions were left running, once there
/// are any, and `mosh --kill` ends them, asking first if one is attached.
#[test]
fn forgotten_sessions_are_counted_and_ended() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("kill", 62090);
    let login = |peer| {
        let pane = host.pane(peer, "", "", (100, 60), "localhost");
        pane.wait("the prompt", |s| s.lines().any(|l| l.ends_with(['$', '#'])));
        pane
    };
    let kill = |answer: &str| {
        let mosh = release_dir().join("mosh");
        let command = format!(
            "echo {answer} | {} --kill --server='{}' localhost 1 2>&1",
            mosh.display(),
            host.server()
        );
        let out = Command::new("sh")
            .args(["-c", &command])
            .output()
            .expect("run sh");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        println!("{text}");
        (out.status.code(), text)
    };
    const LINE: &str = "Mosh: 1 session is still running here: mosh --ls HOST shows it.";
    let one = login(Peer::Ours);
    let two = login(Peer::Ours);
    let screens = one.wait_for("$") + &two.wait_for("$");
    assert!(!screens.contains("still running here"), "{screens}");
    two.close_window();
    host.wait_ls("one left running", |s| s.contains("detached"));
    let stock = login(Peer::Stock);
    stock.wait_for(LINE);
    // Upstream's own warning, for the sessions of stock servers, leaves it out.
    let listed = format!("mosh [{}]", host.server_pid(2));
    assert!(!stock.wait_for("$").contains(&listed));

    let (code, text) = kill("n");
    assert!(code == Some(3) && text.contains("goes on"), "{text}");
    let (code, text) = kill("y");
    assert!(code == Some(0) && text.contains("was ended"), "{text}");
    one.wait_exit();
    let list = host.wait_ls("two sessions", |s| s.lines().count() == 3);
    assert!(!list.contains("\n1 "), "{list}");
    let (code, text) = kill("y");
    assert!(
        code == Some(2) && text.contains("there is no session 1"),
        "{text}"
    );
    let killed = host.run("kill 2 < /dev/null");
    assert!(
        killed.contains("Session 2") && killed.contains("was ended"),
        "{killed}"
    );
    stock.keys(&["exit", "Enter"]);
    stock.wait_exit();
}

/// A notification raised while nobody is attached shows in the list and in
/// the terminal that attaches, until the user types. What an earlier client
/// copied does not reach the new one; the same text copied again does, and a
/// second time too.
#[test]
fn what_waits_reaches_the_next_client() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    // One session at a time, so the ports of another test do.
    let host = Host::new("waits", 62020);
    let program = "sh -c 'echo ready; while read -r word; do case $word in \
         copy) printf \"\\033]52;c;Y29waWVk\\007\";; \
         notify) sleep 3; printf \"\\033]9;build done\\007\";; \
         esac; echo did $word; done'";
    let copies = |pane: &Pane| pane.tmux(&["list-buffers", "-F", "#{buffer_sample}"]);
    let copy = |pane: &Pane, word: &str| {
        pane.keys(&[word, "Enter"]);
        wait_until("the copy", || copies(pane) == "copied\n");
        pane.tmux(&["delete-buffer"]);
    };
    let first = host.start(Peer::Ours, (80, 24), program);
    first.wait_line("ready");
    copy(&first, "copy");
    first.keys(&["notify", "Enter"]);
    first.close_window();
    let list = host.wait_ls("the notification", |s| s.contains("WAITING FOR YOU"));
    println!("{list}");
    assert!(list.contains("WAITING FOR YOU: build done"), "{list}");

    let second = host.attach(Peer::Ours, "", (80, 24));
    second.wait_for("did notify");
    wait_until("the notification", || {
        second.tmux(&["display", "-p", "#{window_bell_flag}"]) == "1\n"
    });
    assert_eq!(copies(&second), "", "an old copy came again");
    host.wait_ls("it still waits", |s| s.contains("WAITING FOR YOU"));
    copy(&second, "copy");
    copy(&second, "copy");
    host.wait_ls("nothing waits", |s| !s.contains("WAITING FOR YOU"));
    second.keys(&["C-d"]);
    second.wait_exit();
}

/// An attach that never shows the session leaves it alone: the client is
/// closed at once, or no answer of the server reaches it until it gives up.
/// The client that has the session keeps it all the while, and so does the
/// next attach, which works. Once an attach has shown the session it can end
/// it. `port` and the five after it.
fn unseen_attach_changes_nothing(peer: Peer, port: u16) {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new(&format!("unseen{port}"), port);
    let program = Program::new(&format!("unseen{port}"));
    let mosh = |peer: Peer, server: &str, port: u16, rest: &str| {
        let (mosh, relay) = match peer {
            Peer::Stock => (mosh_tests::upstream::get().mosh.clone(), ""),
            Peer::Ours => (
                format!("{}/mosh", release_dir().display()),
                " --relay=never",
            ),
        };
        let command = format!("{mosh}{relay} --server='{server}' -p {port} {rest}");
        Pane::new((100, 24), &command)
    };
    let first = mosh(
        Peer::Ours,
        &host.server(),
        port,
        &format!("localhost -- {}", program.command()),
    );
    first.wait_line("ready");
    let network = Network::new(&host, port + 1);
    let attach = || {
        let server = network.server.display().to_string();
        match peer {
            Peer::Stock => mosh(peer, &format!("{server} attach 1"), port + 1, "localhost"),
            Peer::Ours => mosh(peer, &server, port + 1, "--attach localhost 1"),
        }
    };
    let still_there = |word: &str| {
        assert!(
            runs(program.pid()),
            "{word}: the attach ended the session; the client that had it:\n{}",
            first.tmux(&["capture-pane", "-p"])
        );
        first.keys(&[word, "Enter"]);
        first.wait("the echo", |s| s.matches(word).count() == 2);
    };

    network.set("delay 300");
    for word in ["closed1", "closed2"] {
        let closed = attach();
        closed.wait_client();
        closed.close_window();
        still_there(word);
    }
    network.set("delay 0");
    network.set("loss-down 1");
    let blocked = attach();
    let end = blocked.wait_exit();
    println!("{}", end.trim());
    assert!(end.contains("did not make a successful connection"));
    still_there("blocked");

    network.set("loss-down 0");
    let shown = attach();
    shown.wait_for("blocked");
    let end = first.wait_exit();
    assert!(end.contains("now open in another terminal"), "{end}");
    std::thread::sleep(Duration::from_millis(500));
    shown.keys(&["C-^", "."]);
    assert!(shown.wait_exit().contains("[mosh is exiting.]"));
    wait_until("the program to end", || !runs(program.pid()));

    // A new session's first client ends it, seen or not.
    network.set("delay 2000");
    let _ = std::fs::remove_file(&program.pid_file);
    let new = mosh(
        peer,
        &network.server.display().to_string(),
        port + 1,
        &format!("localhost -- {}", program.command()),
    );
    new.wait_client();
    host.wait_ls("the new session", |s| s.contains("starting"));
    new.close_window();
    host.wait_ls("no session", |s| s.contains("No mosh sessions"));
}

#[test]
fn unseen_attach_changes_nothing_ours() {
    unseen_attach_changes_nothing(Peer::Ours, 62051);
}

#[test]
fn unseen_attach_changes_nothing_stock() {
    unseen_attach_changes_nothing(Peer::Stock, 62061);
}

/// Every client uses the same single port. The one that is replaced, awake or
/// asleep, is still told so, and the new one works meanwhile.
#[test]
fn one_port_for_every_client() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("port", 62067);
    let program = Program::new("port");
    let mosh = |rest: &str| {
        let mosh = release_dir().join("mosh");
        let server = host.server();
        let command = format!("{} --server='{server}' -p 62067 {rest}", mosh.display());
        Pane::new((100, 24), &command)
    };
    let first = mosh(&format!("localhost -- {}", program.command()));
    first.wait_line("ready");
    let asleep = mosh("--attach localhost");
    asleep.wait_line("ready");
    let end = first.wait_exit();
    assert!(end.contains("now open in another terminal"), "{end}");

    asleep.signal_client(libc::SIGSTOP);
    let current = mosh("--attach localhost");
    current.wait_line("ready");
    current.keys(&["from the new", "Enter"]);
    current.wait("the echo", |s| s.matches("from the new").count() == 2);
    asleep.keys(&["from the old", "Enter"]);
    asleep.signal_client(libc::SIGCONT);
    let end = asleep.wait_exit();
    assert!(end.contains("now open in another terminal"), "{end}");
    assert!(end.contains("MOSH_EXIT=0"), "{end}");
    current.keys(&["after that", "Enter"]);
    let screen = current.wait("the echo", |s| s.matches("after that").count() == 2);
    assert!(!screen.contains("from the old"), "{screen}");
    current.keys(&["C-d"]);
    current.wait_exit();
}

/// Of two attaches at the same moment the later one gets the session, and
/// the other says why it ends, although it never showed the session.
#[test]
fn the_loser_of_two_attaches_is_told() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("two", 62024);
    let first = host.start(Peer::Ours, (100, 24), "sh -c 'echo ready; exec cat'");
    first.wait_line("ready");
    let network = Network::new(&host, 62071);
    network.set("loss 1");
    let mosh = release_dir().join("mosh");
    let loser = Pane::new(
        (100, 24),
        &format!(
            "{} --relay=never --server={} -p 62071 --attach localhost",
            mosh.display(),
            network.server.display()
        ),
    );
    loser.wait_client();
    let winner = host.attach(Peer::Ours, "", (100, 24));
    winner.wait_line("ready");
    network.set("loss 0");
    let end = loser.wait_exit();
    println!("{}", end.trim());
    assert!(end.contains("now open in another terminal"), "{end}");
    winner.keys(&["C-d"]);
    winner.wait_exit();
}

/// Somebody empties the directory of the sockets. The session gets a new one,
/// under its own number or another one if that is taken, and the client says
/// the number that works. A number is not used again soon after its session.
#[test]
fn the_number_a_client_prints_is_right() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("lost", 62074);
    let one = host.start(Peer::Ours, (150, 24), "sh -c 'echo ready-one; exec cat'");
    one.wait_for("ready-one");
    std::fs::remove_dir_all(&host.dir).expect("empty the directory");
    let two = host.start(Peer::Ours, (150, 24), "sh -c 'echo ready-two; exec cat'");
    two.wait_for("ready-two");
    for (pane, number) in [(one, 2), (two, 1)] {
        pane.keys(&["C-^", "d"]);
        let end = pane.wait_exit().replace('\n', "");
        assert!(
            end.contains(&format!("--attach localhost {number}")),
            "{end}"
        );
    }
    let one = host.attach(Peer::Ours, "2", (150, 24));
    one.wait_for("ready-one");
    one.keys(&["C-d"]);
    one.wait_exit();
    let killed = host.run("kill 1 < /dev/null");
    assert!(killed.contains("was ended"), "{killed}");
    let three = host.start(Peer::Ours, (150, 24), "sh -c 'echo ready; exec cat'");
    three.wait_line("ready");
    host.wait_ls("a number not used before", |s| s.contains("\n3 "));
    three.keys(&["C-d"]);
    three.wait_exit();
}

/// The window is closed while the client still waits for its terminal's
/// answers (nobody answers here), in the first 250 ms.
#[test]
fn a_signal_at_the_start_is_not_lost() {
    let client = |mode: &str| {
        // `script` gives it a terminal; its own input stays open.
        let mut child = Command::new("script")
            .args(["-qfc"])
            .arg(format!(
                "stty rows 24 cols 80 && exec {}/mosh-client 127.0.0.1 62079",
                release_dir().display()
            ))
            .arg("/dev/null")
            .env("TERM", "xterm-256color")
            .env("LANG", "C.UTF-8")
            .env("MOSH_KEY", "AAAAAAAAAAAAAAAAAAAAAA")
            .env("MOSH_ATTACHING", mode)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("run script");
        let started = Instant::now();
        let pid = loop {
            let out = Command::new("pgrep")
                .args(["-P", &child.id().to_string(), "mosh-client"])
                .output()
                .expect("run pgrep");
            if let Ok(pid) = String::from_utf8_lossy(&out.stdout).trim().parse::<i32>() {
                break pid;
            }
            assert!(started.elapsed() < TIMEOUT, "the client did not start");
        };
        std::thread::sleep(Duration::from_millis(100));
        signal_process(pid, libc::SIGHUP);
        let sent = Instant::now();
        child.wait().expect("wait");
        sent.elapsed()
    };
    // Nobody is on the port: a new session's client tries to end it for a
    // few seconds; one that attaches has nothing to say.
    assert!(client("") < Duration::from_secs(12));
    assert!(client("1") < Duration::from_secs(2));
}

/// A server has several addresses, and a session goes from one to another
/// (home network, VPN) with the port number the same or not: the sockets are
/// then different ones, and each has to be read.
#[test]
fn attach_through_another_address() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let mut hosts = vec!["127.0.0.2", "127.0.0.1", "127.0.0.2"];
    if std::net::UdpSocket::bind("[::1]:0").is_ok() {
        hosts.insert(1, "::1");
    }
    for ports in ["62084", "62085:62088"] {
        let host = Host::new("addresses", 62084);
        let mosh = |rest: &str| host.by_address(ports, rest);
        let mut current = mosh("--relay=never 127.0.0.1 -- sh -c 'echo ready; exec cat'");
        current.wait_line("ready");

        // An offer on the other address that hears something it cannot use.
        let offer = host.run(&format!("attach 1 -i 127.0.0.2 -p {ports}"));
        let port = offer
            .split("MOSH CONNECT ")
            .nth(1)
            .and_then(|l| l.split(' ').next()?.parse::<u16>().ok())
            .unwrap_or_else(|| panic!("no port: {offer}"));
        let stray = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
        stray
            .send_to(&[0; 64], ("127.0.0.2", port))
            .expect("send a stray datagram");
        std::thread::sleep(Duration::from_millis(300));
        let pid = host.server_pid(1);
        let before = cpu_ticks(pid);
        std::thread::sleep(Duration::from_secs(2));
        let ticks = cpu_ticks(pid) - before;
        assert!(ticks < 20, "{ports}: {ticks} ticks of CPU in 2 s");

        for (i, to) in hosts.iter().enumerate() {
            // ssh must find the socket of this address too
            let relay = if i % 2 == 0 { "never" } else { "always" };
            let next = mosh(&format!("--relay={relay} --attach {to}"));
            next.wait_line("ready");
            let end = current.wait_exit();
            assert!(end.contains("now open in another terminal"), "{to}: {end}");
            let text = format!("through {i}");
            next.keys(&[&text, "Enter"]);
            next.wait("the echo", |s| s.matches(&text).count() == 2);
            current = next;
        }
        current.keys(&["C-d"]);
        current.wait_exit();
    }
}

/// All ports of `-p` are the session's own on its IPv6 address, because the
/// clients it had before are asleep. The next one shares a socket; one on the
/// IPv4 wildcard address, which is free, would never hear from it.
#[test]
fn attach_through_ipv6_with_all_ports_in_use() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    if std::net::UdpSocket::bind("[::1]:0").is_err() {
        eprintln!("skipped: no IPv6 here");
        return;
    }
    for ports in ["62093", "62094:62095"] {
        let host = Host::new("ipv6", 62093);
        let mut clients =
            vec![host.by_address(ports, "--relay=never ::1 -- sh -c 'echo ready; exec cat'")];
        clients[0].wait_line("ready");
        for _ in 0..3 {
            clients[clients.len() - 1].signal_client(libc::SIGSTOP);
            let next = host.by_address(ports, "--relay=never --attach ::1");
            next.wait_line("ready");
            clients.push(next);
        }
        let last = clients.pop().expect("the last client");
        for asleep in &clients {
            asleep.signal_client(libc::SIGCONT);
            let end = asleep.wait_exit();
            assert!(end.contains("now open in another terminal"), "{end}");
        }
        last.keys(&["still here", "Enter"]);
        last.wait("the echo", |s| s.matches("still here").count() == 2);
        last.keys(&["C-d"]);
        last.wait_exit();
    }
}

/// The processor time a process has used, in hundredths of a second.
fn cpu_ticks(pid: i32) -> u64 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).expect("stat");
    let fields: Vec<&str> = stat.rsplit(')').next().unwrap().split(' ').collect();
    // utime and stime, counted from the state, which follows the name
    fields[12].parse::<u64>().unwrap() + fields[13].parse::<u64>().unwrap()
}

/// A new client that falls silent before the server knows that it has the
/// screen does not get the session, and is told so when it speaks again.
#[test]
fn a_new_client_that_was_silent_is_told() {
    let Some(_) = mosh_tests::upstream::require() else {
        return;
    };
    let host = Host::new("silent", 62089);
    let first = host.start(Peer::Ours, (100, 24), "sh -c 'echo ready; exec cat'");
    first.wait_line("ready");
    let network = Network::new(&host, 62055);
    network.set("delay 2000");
    let silent = Pane::new(
        (100, 24),
        &format!(
            "{}/mosh --relay=never --server={} -p 62055 --attach localhost",
            release_dir().display(),
            network.server.display()
        ),
    );
    silent.wait_client();
    // Now the screen is on its way to the client. Nothing after it arrives.
    std::thread::sleep(Duration::from_secs(3));
    network.set("loss 1");
    silent.wait_line("ready");
    host.wait_ls("the end of the attach", |s| s.contains(" attached "));
    network.set("delay 0");
    network.set("loss 0");
    let end = silent.wait_exit();
    assert!(end.contains("now open in another terminal"), "{end}");
    first.keys(&["still here", "Enter"]);
    first.wait("the echo", |s| s.matches("still here").count() == 2);
    first.keys(&["C-d"]);
    first.wait_exit();
}
