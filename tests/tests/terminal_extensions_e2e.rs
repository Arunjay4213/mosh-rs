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
// Ported from: (new; mosh-rs extension, no upstream equivalent)

// End-to-end tests of notifications, keyboard modes, text styles and colour
// queries (PLAN.md 13.3). The real client runs on a pty whose other end is a
// small host terminal written here: it keeps every byte it receives, and it
// answers queries and keeps kitty keyboard stacks as the configured terminal
// would. The remote program prints what the test writes into a FIFO, also
// while the client is stopped or its network is cut, and writes every byte
// it reads from its terminal to a file.
//
// UDP ports 62200-62259.

#![cfg(unix)]

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::UdpSocket;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use mosh::statesync::{ClientCapabilities, Complete, UnacknowledgedKind, UserAction};
use mosh_network::prost::Message;
use mosh_network::proto::host_buffers::{HostMessage, Instruction, Notification, Notifications};
use mosh_network::State;
use mosh_platform::pty::{self, Fork};
use mosh_terminal::UserByte;
use mosh_tests::upstream;

/// Sized for a loaded shared CI runner.
const LONG: Duration = Duration::from_secs(30);

fn next_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(62200);
    let port = NEXT.fetch_add(1, Ordering::Relaxed);
    mosh_tests::udp::kill_listener(port);
    port
}

fn ours(name: &str) -> String {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let status = Command::new(env!("CARGO"))
            .args(["build", "--release", "-p", "mosh", "-p", "mosh-tools"])
            .args(["--bin", "mosh-client", "--bin", "mosh-server"])
            .args(["--bin", "udp-impair"])
            .current_dir(&root)
            .status()
            .expect("run cargo build");
        assert!(status.success(), "cargo build failed");
        std::env::var_os("CARGO_TARGET_DIR")
            .map_or_else(|| root.join("target"), PathBuf::from)
            .join("release")
            .canonicalize()
            .expect("target/release")
    })
    .join(name)
    .display()
    .to_string()
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < LONG, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn show(bytes: &[u8]) -> String {
    bytes.escape_ascii().to_string()
}

/// The host terminal's state, as kitty documents its keyboard protocol.
#[derive(Default)]
struct Model {
    /// The kitty flags it has; None: it does not know the protocol.
    supported: Option<u8>,
    /// Whether it answers OSC 10 and 11.
    colors: bool,
    /// How long its answers take.
    delay: Duration,
    received: Vec<u8>,
    parsed: usize,
    alternate: bool,
    /// Kitty stacks of the main and the alternate screen.
    stacks: [Vec<u8>; 2],
    modify_other_keys: u8,
}

impl Model {
    fn flags(&self) -> u8 {
        *self.stacks[usize::from(self.alternate)]
            .last()
            .unwrap_or(&0)
    }

    /// Reads the complete sequences in what arrived; returns the answers.
    fn parse(&mut self) -> Vec<u8> {
        let mut reply = Vec::new();
        while self.parsed < self.received.len() {
            let rest = &self.received[self.parsed..];
            if rest[0] != 0x1b {
                self.parsed += 1;
                continue;
            }
            let end = match rest.get(1) {
                None => break,
                Some(b'[') => rest[2..].iter().position(|b| (0x40..=0x7e).contains(b)),
                Some(b']' | b'P') => rest[2..].windows(2).position(|w| w == b"\x1b\\"),
                Some(_) => Some(0),
            };
            let Some(end) = end else { break };
            let seq = String::from_utf8_lossy(&rest[1..end + 3]).into_owned();
            self.parsed += end + 3;
            let screen = usize::from(self.alternate);
            let number = |s: &str| s.parse::<u8>().unwrap_or(0);
            if let Some(modes) = seq.strip_prefix("[>4") {
                if let Some(n) = modes.strip_suffix('m') {
                    self.modify_other_keys = number(n.trim_start_matches(';'));
                }
            }
            match seq.as_str() {
                "[c" => reply.extend_from_slice(b"\x1b[?62;22c"),
                "[?1049h" => self.alternate = true,
                "[?1049l" => self.alternate = false,
                "]10;?\x1b" if self.colors => {
                    reply.extend_from_slice(b"\x1b]10;rgb:1111/2222/3333\x1b\\");
                }
                "]11;?\x1b" if self.colors => reply.extend_from_slice(b"\x1b]11;rgb:f0/80/00\x07"),
                _ => {}
            }
            let (Some(supported), Some(s)) = (
                self.supported,
                seq.strip_prefix('[').and_then(|s| s.strip_suffix('u')),
            ) else {
                continue;
            };
            let flags = self.flags();
            let stack = &mut self.stacks[screen];
            match s.split_at(s.len().min(1)) {
                ("?", "") => reply.extend_from_slice(format!("\x1b[?{flags}u").as_bytes()),
                (">", n) => stack.push(number(n) & supported),
                ("<", _) => {
                    assert!(stack.pop().is_some(), "popped an empty keyboard stack");
                }
                ("=", n) => {
                    let n = number(n.trim_end_matches(";1")) & supported;
                    *stack
                        .last_mut()
                        .expect("CSI = u without an entry of its own") = n;
                }
                _ => {}
            }
        }
        reply
    }
}

/// What a session is made of.
struct Setup {
    client: String,
    server: String,
    kitty: Option<u8>,
    colors: bool,
    delay: Duration,
    /// Typed as soon as the client asks its questions.
    typed_early: &'static [u8],
    env: Vec<(&'static str, String)>,
    /// Through `udp-impair`, so that the network can be cut.
    proxy: bool,
    /// Start the client from an interactive shell, which can resume it.
    shell: bool,
}

impl Setup {
    fn new() -> Setup {
        Setup {
            client: ours("mosh-client"),
            server: ours("mosh-server"),
            kitty: None,
            colors: false,
            delay: Duration::ZERO,
            typed_early: b"",
            env: Vec::new(),
            proxy: false,
            shell: false,
        }
    }

    fn env(mut self, name: &'static str, value: &str) -> Setup {
        self.env.push((name, value.to_string()));
        self
    }

    fn kitty(mut self, flags: u8) -> Setup {
        self.kitty = Some(flags);
        self
    }

    fn start(self) -> Session {
        let port = next_port();
        let dir = std::env::temp_dir().join(format!("mosh-ext-{}-{port}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).expect("create the test directory");
        let status = Command::new("mkfifo").arg(dir.join("fifo")).status();
        assert!(status.expect("run mkfifo").success());
        let script = "stty raw -echo; cd \"$0\"; cat </dev/tty >keys & \
             exec 3<>fifo; printf REMOTE-READY; \
             while read -r line <&3; do \
               if [ \"$line\" = exit ]; then kill $!; exit; fi; printf \"$line\"; \
             done";
        let mut server = Command::new(&self.server)
            .args(["new", "-i", "127.0.0.1", "-p", &port.to_string(), "--"])
            .args(["bash", "-c", script])
            .arg(&dir)
            .env("LC_ALL", "C.UTF-8")
            .env("TERM", "xterm-256color")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("run mosh-server");
        let key = BufReader::new(server.stdout.take().expect("stdout"))
            .lines()
            .map_while(Result::ok)
            .find_map(|l| {
                Some(
                    l.strip_prefix("MOSH CONNECT ")?
                        .split_once(' ')?
                        .1
                        .to_string(),
                )
            })
            .expect("MOSH CONNECT line");
        let _ = server.wait();

        let mut client_port = port;
        let proxy = self.proxy.then(|| {
            client_port = next_port();
            let control = next_port();
            let child = Command::new(ours("udp-impair"))
                .args(["--listen", &format!("127.0.0.1:{client_port}")])
                .args(["--target", &format!("127.0.0.1:{port}")])
                .args(["--control", &format!("127.0.0.1:{control}")])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("run udp-impair");
            (child, control)
        });

        let client = [self.client, "127.0.0.1".into(), client_port.to_string()];
        let argv = if self.shell {
            vec!["bash".into(), "--norc".into(), "-i".into()]
        } else {
            client.to_vec()
        };
        let mut env: Vec<(String, String)> = [
            ("LC_ALL", "C.UTF-8"),
            ("TERM", "xterm-256color"),
            ("TERM_PROGRAM", ""),
            ("LC_TERMINAL", ""),
            ("TMUX", ""),
            ("PS1", "SHELL> "),
            ("MOSH_KEY", key.trim()),
        ]
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .to_vec();
        env.extend(self.env.into_iter().map(|(n, v)| (n.to_string(), v)));
        let (master, child) = match pty::forkpty(80, 24).expect("forkpty") {
            Fork::Child => {
                pty::exec(&argv, &env);
                std::process::exit(127);
            }
            Fork::Parent { master, child } => (master, child),
        };
        let model = Arc::new(Mutex::new(Model {
            supported: self.kitty,
            colors: self.colors,
            delay: self.delay,
            ..Model::default()
        }));
        {
            let model = model.clone();
            let mut tty = File::from(master.try_clone().expect("dup"));
            let mut typed_early = self.typed_early;
            std::thread::spawn(move || {
                let mut buf = [0u8; 65536];
                while let Ok(n @ 1..) = tty.read(&mut buf) {
                    let mut model = model.lock().unwrap();
                    model.received.extend_from_slice(&buf[..n]);
                    let reply = model.parse();
                    let delay = model.delay;
                    drop(model);
                    if !reply.is_empty() {
                        let _ = tty.write_all(std::mem::take(&mut typed_early));
                        std::thread::sleep(delay);
                        let _ = tty.write_all(&reply);
                    }
                }
            });
        }
        let session = Session {
            port,
            dir,
            master,
            child,
            proxy,
            model,
            ended: false,
        };
        if self.shell {
            session.wait_text("SHELL> ");
            session.type_keys(format!("{}\r", client.join(" ")).as_bytes());
        }
        session.wait_text("REMOTE-READY");
        session
    }
}

struct Session {
    port: u16,
    dir: PathBuf,
    master: OwnedFd,
    child: i32,
    proxy: Option<(Child, u16)>,
    model: Arc<Mutex<Model>>,
    ended: bool,
}

impl Session {
    /// Makes the remote program print this (backslash escapes as in printf).
    fn remote(&self, text: &str) {
        let mut fifo = File::options()
            .append(true)
            .open(self.dir.join("fifo"))
            .expect("open the FIFO");
        writeln!(fifo, "{text}").expect("write to the FIFO");
    }

    /// The same, and waits until its effects are on the host terminal.
    fn remote_shown(&self, text: &str, mark: &str) {
        self.remote(&format!("{text}{mark}"));
        self.wait_text(mark);
        // What goes out after a frame (keyboard mode, notifications) is
        // written before the next frame.
        self.remote(&format!("{mark}+"));
        self.wait_text("+");
    }

    fn type_keys(&self, bytes: &[u8]) {
        let mut tty = File::from(self.master.try_clone().expect("dup"));
        tty.write_all(bytes).expect("write to the pty");
    }

    /// Every byte the remote program has read.
    fn keys(&self) -> Vec<u8> {
        std::fs::read(self.dir.join("keys")).unwrap_or_default()
    }

    fn wait_keys(&self, want: &[u8]) {
        let start = Instant::now();
        while self.keys() != want {
            assert!(
                start.elapsed() < LONG,
                "the program read {:?}, not {:?}",
                show(&self.keys()),
                show(want)
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn received(&self) -> Vec<u8> {
        self.model.lock().unwrap().received.clone()
    }

    fn count(&self, text: &str) -> usize {
        self.received()
            .windows(text.len())
            .filter(|w| *w == text.as_bytes())
            .count()
    }

    fn wait_text(&self, text: &str) {
        let start = Instant::now();
        while self.count(text) == 0 {
            assert!(
                start.elapsed() < LONG,
                "{text:?} did not arrive; received: {}",
                show(&self.received())
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Every OSC the host terminal got, without the ones that set titles.
    fn notifications(&self) -> Vec<String> {
        let received = self.received();
        let text = String::from_utf8_lossy(&received).into_owned();
        text.split("\x1b]")
            .skip(1)
            .filter_map(|s| s.split(['\x07', '\x1b']).next())
            .filter(|s| ["9;", "777;", "99;"].iter().any(|p| s.starts_with(p)))
            .map(str::to_string)
            .collect()
    }

    fn signal(&self, signal: i32) {
        // SAFETY: kill(2) on this test's own child.
        unsafe { libc::kill(self.child, signal) };
    }

    fn control(&self, command: &str) {
        let control = self.proxy.as_ref().expect("a proxy").1;
        let socket = UdpSocket::bind("127.0.0.1:0").expect("bind");
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        socket
            .send_to(command.as_bytes(), ("127.0.0.1", control))
            .expect("send");
        let mut buf = [0u8; 256];
        socket.recv(&mut buf).expect("the proxy's answer");
    }

    /// Waits for the client to end by itself and checks that the terminal's
    /// keyboard is as before.
    fn wait_exit(&mut self) {
        let start = Instant::now();
        let mut status = 0;
        // SAFETY: waitpid(2) on this test's own child.
        while unsafe { libc::waitpid(self.child, &mut status, libc::WNOHANG) } == 0 {
            assert!(
                start.elapsed() < LONG,
                "the client did not exit; received: {}",
                show(&self.received())
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        self.ended = true;
        self.keyboard_is_restored();
    }

    fn keyboard_is_restored(&self) {
        std::thread::sleep(Duration::from_millis(100)); // the reader thread
        let model = self.model.lock().unwrap();
        assert_eq!(model.stacks, [vec![], vec![]], "kitty stacks at the end");
        assert_eq!(model.modify_other_keys, 0, "modifyOtherKeys at the end");
    }

    fn flags(&self) -> u8 {
        self.model.lock().unwrap().flags()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.ended {
            self.signal(libc::SIGKILL);
            let mut status = 0;
            // SAFETY: waitpid(2) on this test's own child.
            unsafe { libc::waitpid(self.child, &mut status, 0) };
        }
        if let Some((proxy, _)) = &mut self.proxy {
            let _ = proxy.kill();
            let _ = proxy.wait();
        }
        mosh_tests::udp::kill_listener(self.port);
        let _ = std::fs::remove_dir_all(&self.dir);
        let _ = self.master.as_raw_fd();
    }
}

#[test]
fn notifications_reach_the_terminal_in_its_own_form() {
    // What programs send, and what each kind of terminal gets.
    let sent = [
        r"\033]9;build done\007",
        r"\033]777;notify;Title;with ; semicolon\033\\",
        r"\033]99;i=1:d=0;Kitty\033\\",
        r"\033]99;i=1:d=1:p=body;two parts\033\\",
        // Not notifications: progress, and ConEmu's other commands.
        r"\033]9;4;1;50\007",
        r"\033]9;9;/tmp\007",
        // Control characters, plain and in base64, where ESC, BEL, C1 CSI and
        // a right-to-left override can be written.
        r"\033]777;notify;a\tb;c\001d\007",
        r"\033]99;e=1;eBtdOTs0OzMHCsKbMzFteeKArno=\033\\",
    ];
    for (mode, want) in [
        (
            "osc9",
            vec![
                "9;build done",
                "9;Title: with ; semicolon",
                "9;Kitty: two parts",
            ],
        ),
        (
            "osc777",
            vec![
                "777;notify;mosh;build done",
                "777;notify;Title;with , semicolon",
                "777;notify;Kitty;two parts",
            ],
        ),
        ("bell", vec![]),
        ("off", vec![]),
    ] {
        let s = Setup::new().env("MOSH_NOTIFY", mode).start();
        let bells = s.count("\x07");
        for text in &sent {
            s.remote(text);
        }
        s.remote_shown("", "DONE");
        let got = s.notifications();
        assert_eq!(got[..want.len()], want, "{mode}");
        assert_eq!(
            got.len(),
            if want.is_empty() { 0 } else { 5 },
            "{mode}: {got:?}"
        );
        assert!(
            got.iter().all(|n| !n.chars().any(char::is_control)),
            "{mode}: control characters in {got:?}"
        );
        // Every sequence of ours ends in ESC \, so each BEL is a bell.
        assert_eq!(s.count("\x07") - bells, if mode == "bell" { 5 } else { 0 });
    }

    // Kitty: base64 text, which cannot end the sequence.
    let s = Setup::new().env("TERM", "xterm-kitty").start();
    s.remote_shown(r"\033]777;notify;Hi;there\007", "DONE");
    let got = s.notifications();
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got[0].ends_with(":d=0:e=1:p=title;SGk="), "{got:?}");
    assert!(got[1].ends_with(":d=1:e=1:p=body;dGhlcmU="), "{got:?}");
    // A program that asks whether OSC 99 works is told yes.
    s.remote(r"\033]99;i=q:p=?;\033\\");
    s.wait_keys(b"\x1b]99;i=q:p=?;p=title,body\x1b\\");

    // tmux: passed through, and a bell for when that is off.
    let s = Setup::new().env("TMUX", "x,1,0").start();
    s.remote_shown(r"\033]9;hey\007", "DONE");
    s.wait_text("\x1bPtmux;\x1b\x1b]777;notify;mosh;hey\x1b\x1b\\\x1b\\\x07");
}

/// The numbers in `n1`, `n2`, ... of what arrived, or the text of others.
fn bodies(s: &Session) -> Vec<String> {
    s.notifications()
        .iter()
        .map(|n| n.trim_start_matches("9;").to_string())
        .collect()
}

fn names(range: std::ops::RangeInclusive<u32>) -> Vec<String> {
    range.map(|n| format!("n{n}")).collect()
}

#[test]
fn notifications_raised_offline_arrive_once_and_in_order() {
    let setup = Setup {
        proxy: true,
        ..Setup::new().env("MOSH_NOTIFY", "osc9")
    };
    let s = setup.start();
    s.remote_shown(r"\033]9;n1\007", "FIRST");
    assert_eq!(bodies(&s), names(1..=1));

    // The client's process is stopped, as when a laptop sleeps.
    s.signal(libc::SIGSTOP);
    for n in 2..=4 {
        s.remote(&format!(r"\033]9;n{n}\007"));
        std::thread::sleep(Duration::from_millis(300));
    }
    assert_eq!(bodies(&s), names(1..=1));
    s.signal(libc::SIGCONT);
    s.remote_shown("", "SECOND");
    assert_eq!(bodies(&s), names(1..=4));

    // The network is cut, for more notifications than are kept.
    s.control("blackout 4000");
    for n in 5..=16 {
        s.remote(&format!(r"\033]9;n{n}\007"));
        std::thread::sleep(Duration::from_millis(100));
    }
    s.remote_shown("", "THIRD");
    let mut want = names(1..=4);
    want.push("mosh: 4 more notifications".into());
    want.extend(names(9..=16));
    assert_eq!(bodies(&s), want);

    // Lost and repeated packets change nothing.
    s.control("loss 0.4");
    for n in 17..=20 {
        s.remote(&format!(r"\033]9;n{n}\007"));
        std::thread::sleep(Duration::from_millis(200));
    }
    s.remote_shown("", "FOURTH");
    want.extend(names(17..=20));
    assert_eq!(bodies(&s), want);
}

#[test]
fn the_last_notification_before_the_program_exits_arrives() {
    let mut s = Setup::new().env("MOSH_NOTIFY", "osc9").start();
    s.remote(r"\033]9;finished\007");
    s.remote("exit");
    s.wait_exit();
    assert_eq!(bodies(&s), ["finished"]);
}

#[test]
fn the_notify_command_gets_the_text_only_in_its_environment() {
    let s = Setup::new().start(); // for its directory
    let program = s.dir.join("notify me");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\nprintf '%s|%s|%s|%s|%s\\n' \"$#\" \"$MOSH_NOTIFY_KIND\" \
             \"$MOSH_NOTIFY_TITLE\" \"$MOSH_NOTIFY_BODY\" \"$MOSH_NOTIFY_HOST\" >>'{0}'\n\
             ls -l /proc/self/fd >>'{0}.fds'\n",
            s.dir.join("log").display()
        ),
    )
    .expect("write the program");
    let status = Command::new("chmod").arg("+x").arg(&program).status();
    assert!(status.expect("chmod").success());
    let c = Setup::new()
        .env("MOSH_NOTIFY", "off")
        .env("MOSH_NOTIFY_COMMAND", &program.display().to_string())
        .start();
    let log = || std::fs::read_to_string(s.dir.join("log")).unwrap_or_default();
    let mut want = String::new();
    let hostile = "$(touch pwned) `id` '; id; \" -n";
    c.remote(&format!(r"\033]777;notify;{hostile};b\007"));
    let (title, body) = hostile.split_once(';').expect("a semicolon");
    want += &format!("0|notification|{title}|{};b|127.0.0.1\n", body.trim());
    wait_for("the first command", || log() == want);
    c.remote(r"\007");
    want += "0|bell|||127.0.0.1\n";
    wait_for("the bell", || log() == want);
    assert!(c.notifications().is_empty());
    if cfg!(target_os = "linux") {
        let fds = std::fs::read_to_string(s.dir.join("log.fds")).expect("fds");
        assert!(!fds.contains("socket:"), "inherited a socket:\n{fds}");
    }
}

#[test]
fn keys_arrive_in_the_encoding_the_program_asked_for() {
    keys_and_modes(Setup::new().kitty(31));
}

/// With scrollback, the client switches the host terminal's screen when the
/// program does.
#[test]
fn keys_and_modes_with_scrollback() {
    keys_and_modes(Setup::new().kitty(31).env("MOSH_SCROLLBACK", "1"));
}

fn keys_and_modes(setup: Setup) {
    let mut s = setup.start();
    let mut want = Vec::new();
    let mut check = |s: &Session, typed: &[u8], sent: &[u8]| {
        s.type_keys(typed);
        want.extend_from_slice(sent);
        s.wait_keys(&want);
    };
    check(&s, b"a\r", b"a\r");
    assert_eq!(s.flags(), 0);

    // What Claude Code sends once `CSI ? u` was answered.
    s.remote_shown(r"\033[?u\033[<u\033[>5u\033[>4;2m", "ON");
    check(&s, b"", b"\x1b[?0u");
    assert_eq!(s.flags(), 5);
    assert_eq!(s.model.lock().unwrap().modify_other_keys, 2);
    check(&s, b"\x1b[13;2u", b"\x1b[13;2u"); // Shift+Enter
    check(&s, b"\x1b[13;5u", b"\x1b[13;5u"); // Ctrl+Enter
    check(&s, b"\x1b[27;2;13~", b"\x1b[27;2;13~");
    check(&s, "\u{e9}\x1b[A".as_bytes(), "\u{e9}\x1b[A".as_bytes());
    s.type_keys(b"\x1b[1"); // one key in two reads
    std::thread::sleep(Duration::from_millis(10));
    check(&s, b"3;2u", b"\x1b[13;2u");
    check(&s, b"\x1b[", b"\x1b["); // not a whole key: sent after a moment

    // Exactly the flags the program asks for: with one more, WezTerm sends
    // Shift+1 as a sequence instead of `!`.
    s.remote_shown(r"\033[=1;1u", "FEWER");
    assert_eq!(s.flags(), 1);
    check(&s, b"!\x1b[97;6u", b"!\x1b[97;6u");

    // Each screen has its own stack.
    s.remote_shown(r"\033[?1049h\033[?u", "ALT");
    check(&s, b"", b"\x1b[?0u");
    assert_eq!(s.flags(), 0);
    s.remote_shown(r"\033[>31u", "ALTON");
    assert_eq!(s.flags(), 31);
    s.remote_shown(r"\033[?1049l\033[?u", "MAIN");
    check(&s, b"", b"\x1b[?1u");
    assert_eq!(s.flags(), 1);
    s.remote_shown(r"\033[<u\033[>4m\033[?u", "OFF");
    check(&s, b"", b"\x1b[?0u");
    assert_eq!(s.flags(), 0);
    assert_eq!(s.model.lock().unwrap().modify_other_keys, 0);

    s.remote_shown(r"\033[>31u\033[>4;1m", "AGAIN");
    s.remote("exit");
    s.wait_exit();
}

#[test]
fn the_server_claims_only_what_the_terminal_has() {
    // A terminal without the protocol: the query is not answered.
    let s = Setup::new().start();
    s.remote_shown(r"\033[?u\033[>1u\033]11;?\007\033[c", "ON");
    s.wait_keys(b"\x1b[?62c");
    assert_eq!(s.count("\x1b[>1u"), 0);

    // One with a part of it.
    let s = Setup::new().kitty(1).start();
    s.remote_shown(r"\033[>31u\033[?u", "ON");
    s.wait_keys(b"\x1b[?1u");
    assert_eq!(s.flags(), 1);

    // The user said no.
    let s = Setup::new().kitty(31).env("MOSH_KEYBOARD", "off").start();
    s.remote_shown(r"\033[?u\033[>31u\033[>4;2m\033[c", "ON");
    s.wait_keys(b"\x1b[?62c");
    assert_eq!(s.count("\x1b[?u") + s.count("\x1b[>"), 0);
}

/// Local echo while every key is an escape sequence: a typed letter shows
/// although the remote program never prints it.
#[test]
fn keys_in_the_new_encoding_are_predicted() {
    let s = Setup {
        proxy: true,
        ..Setup::new()
            .kitty(31)
            .env("MOSH_PREDICTION_DISPLAY", "always")
    }
    .start();
    s.remote_shown(r"\033[>31u", "SET");
    s.control("delay 300");
    // One right prediction, so that the client shows the next ones.
    s.type_keys(b"\x1b[97;1;97u\x1b[97;1:3u");
    s.remote("a");
    std::thread::sleep(Duration::from_secs(3));
    s.type_keys(b"\x1b[57441;2u\x1b[122:90;2;90u\x1b[122:90;2:3u");
    s.wait_text("Z");
    // A release or modifier key by itself is no text.
    assert_eq!(s.count("122") + s.count("574"), 0);
}

/// A terminal at the far end of a slow link answers after the client gave up
/// waiting. The answers must not reach the program as keys.
#[test]
fn late_answers_still_count() {
    let s = Setup {
        colors: true,
        delay: Duration::from_millis(700),
        typed_early: b"early\x1b[A",
        ..Setup::new().kitty(5)
    }
    .start();
    std::thread::sleep(Duration::from_secs(3));
    s.wait_keys(b"early\x1b[A");
    s.remote_shown(r"\033[?u\033[>31u\033]10;?\007", "ON");
    s.wait_keys(b"early\x1b[A\x1b[?0u\x1b]10;rgb:1111/2222/3333\x1b\\");
    assert_eq!(s.flags(), 5);
}

/// The ways terminals send `Ctrl-^` and then `.`: the escape key, which
/// ends the session.
#[test]
fn the_escape_key_quits_in_every_encoding() {
    let sequences: [(&str, &[&[u8]]); 9] = [
        (r"", &[b"\x1e", b"."]),
        // US keyboard, Ctrl+Shift+6, without and with alternate keys.
        (r"\033[>5u", &[b"\x1b[54:94;6u", b"."]),
        (r"\033[>1u", &[b"\x1b[54;6u."]),
        // The terminal left the mode only after the second key was typed.
        (r"\033[>31u", &[b"\x1b[54:94;6u", b"\x1b[46;1u"]),
        // Every event: modifiers, releases, text, Num Lock on.
        (
            r"\033[>31u",
            &[
                b"\x1b[57442;133u\x1b[57441;134u\x1b[54:94;134u",
                b"\x1b[54:94;134:3u\x1b[57441;134:3u\x1b[57442;133:3u",
                b"\x1b[46;129;46u",
            ],
        ),
        // A German keyboard: `^` is a key of its own.
        (r"\033[>5u", &[b"\x1b[94:176:96;5u", b"."]),
        // A Russian layout, US key names as the base.
        (r"\033[>5u", &[b"\x1b[54:44:54;6u", b"."]),
        (r"\033[>4;2m", &[b"\x1b[27;6;94~", b"."]),
        (r"\033[>4;2m", &[b"\x1b[27;6;54~", b"\x1b[27;1;46~"]),
    ];
    for (setting, reads) in sequences {
        let mut s = Setup::new().kitty(31).start();
        s.remote_shown(setting, "SET");
        for read in reads {
            s.type_keys(read);
            std::thread::sleep(Duration::from_millis(100));
        }
        s.wait_exit();
        assert_eq!(s.count("[mosh is exiting.]"), 1, "{setting} {reads:?}");
    }

    // Split anywhere, byte by byte.
    let mut s = Setup::new().kitty(31).start();
    s.remote_shown(r"\033[>31u", "SET");
    for byte in b"\x1b[54:94;6u\x1b[46;1u" {
        s.type_keys(&[*byte]);
        std::thread::sleep(Duration::from_millis(5));
    }
    s.wait_exit();
}

#[test]
fn the_escape_key_can_be_sent_and_suspends() {
    let s = Setup {
        shell: true,
        ..Setup::new().kitty(31)
    }
    .start();
    s.remote_shown(r"\033[>5u", "SET");
    assert_eq!(s.flags(), 5);

    // Escape key twice sends it once, as it was typed.
    s.type_keys(b"\x1b[54:94;6u");
    s.wait_text("Ctrl-Z suspends,");
    assert_eq!(s.flags(), 0, "plain keys while the escape key waits");
    s.type_keys(b"^");
    s.wait_keys(b"\x1b[54:94;6u");
    s.remote_shown("", "AFTER");
    assert_eq!(s.flags(), 5);

    // Suspend: the shell gets its terminal back, and the mode returns.
    s.type_keys(b"\x1b[54:94;6u");
    std::thread::sleep(Duration::from_millis(300));
    s.type_keys(b"\x1a");
    s.wait_text("[mosh is suspended.]");
    s.wait_text("Stopped");
    s.keyboard_is_restored();
    s.type_keys(b"fg\r");
    s.remote_shown("", "BACK");
    assert_eq!(s.flags(), 5);

    // Detach, with both keys typed before the terminal has changed its mode.
    s.type_keys(b"\x1b[54:94;6u\x1b[100u");
    s.wait_text("[mosh is detached.]");
    s.keyboard_is_restored();
}

#[test]
fn colours_and_text_styles() {
    let setup = Setup {
        colors: true,
        ..Setup::new()
    };
    let s = setup.start();
    s.remote_shown(r"\033]10;?\033\\\033]11;?\007", "COLOURS");
    // Ended by ESC \\ whatever the query ended with.
    s.wait_keys(b"\x1b]10;rgb:1111/2222/3333\x1b\\\x1b]11;rgb:f0f0/8080/0000\x1b\\");
    s.remote_shown(
        r"\033[2mdim\033[0;9mstruck\033[0;4:3;58:2::1:2:3mcurly\033[m",
        "STYLES",
    );
    for want in [
        "\x1b[0;2mdim",
        "\x1b[0;9mstruck",
        "\x1b[4:3m",
        "\x1b[58:2::1:2:3m",
    ] {
        assert_eq!(s.count(want), 1, "{want:?} in {}", show(&s.received()));
    }
}

/// Everything at once, with a stock program on the other side: the same
/// screen text, no new sequences, and the same keys.
#[test]
fn stock_peers_see_no_difference() {
    let Some(stock) = upstream::require() else {
        return;
    };
    let all = r"\033[?u\033[>31u\033[>4;2m\033]9;note\007\033]99;i=1:p=?;\033\\\033]10;?\007\033[2;9;4:3;58:5:1mX\033[m\033[c";
    for (client, server) in [
        (stock.client.clone(), ours("mosh-server")),
        (ours("mosh-client"), stock.server.clone()),
        (stock.client.clone(), stock.server.clone()),
    ] {
        let mut s = Setup {
            client: client.clone(),
            server: server.clone(),
            colors: true,
            ..Setup::new().kitty(31)
        }
        .start();
        let start = s.received().len();
        s.remote_shown(all, "ALL");
        let shown = s.received()[start..].to_vec();
        let text = show(&shown);
        for new in [
            "]9;", "]777;", "[>", "[?u", ";2m", ";9m", "4:3", "58:", "58;",
        ] {
            assert!(!text.contains(new), "{client} {server}: {new} in {text}");
        }
        assert!(text.contains('X'), "{text}");
        s.type_keys(b"\x1b[13;2u");
        s.wait_keys(b"\x1b[?62c\x1b[13;2u");
        s.type_keys(b"\x1e.");
        s.wait_exit();
    }
}

/// What `Complete::last_unacknowledged_notification` answers, for a list of
/// sessions: it is there until the user types after the client showed it.
#[test]
fn what_waits_for_the_user() {
    let mut server = Complete::new(80, 24);
    server.collect_notifications();
    let waiting = |s: &Complete| {
        s.last_unacknowledged_notification()
            .map(|n| n.title + &n.body)
    };
    let act = |s: &mut Complete, c: UserAction| {
        s.act_action(c);
    };
    let capabilities = ClientCapabilities {
        notifications: true,
        ..Default::default()
    };
    act(&mut server, UserAction::Capabilities(&capabilities));
    assert_eq!(waiting(&server), None);

    server.act(b"\x07");
    let bell = server.last_unacknowledged_notification().expect("a bell");
    assert_eq!(bell.kind, UnacknowledgedKind::Bell);
    assert!(bell.time.elapsed().expect("a past time") < LONG);
    server.act(b"\x1b]777;notify;Claude;needs you\x07");
    server.act(b"\x07"); // replaces no text
    assert_eq!(waiting(&server).as_deref(), Some("Claudeneeds you"));

    // Typed before the client can have shown it: still waiting.
    let key = UserByte::new(b"x"[0]);
    act(&mut server, UserAction::UserByte(&key));
    assert!(waiting(&server).is_some());
    // Shown, but nobody typed: still waiting.
    server.notifications_acknowledged(&server.clone());
    assert!(waiting(&server).is_some());
    act(&mut server, UserAction::UserByte(&key));
    assert_eq!(waiting(&server), None);
}

/// Another client takes the session over: it is told about what the first one
/// did not get, and about the keyboard mode, only if it asks.
#[test]
fn a_second_client_starts_afresh() {
    let capabilities = ClientCapabilities {
        notifications: true,
        keyboard: Some(31),
        ..Default::default()
    };
    let mut server = Complete::new(80, 24);
    server.collect_notifications();
    server.act_action(UserAction::Capabilities(&capabilities));
    server.act(b"\x1b[>5u\x1b]9;seen\x07");
    server.notifications_acknowledged(&server.clone());
    server.act(b"\x1b]9;missed\x07");

    server.start_new_client();
    let blank = Complete::new(80, 24);
    assert_eq!(server.act(b"\x1b[?u"), b"");
    let stock = HostMessage::decode(server.diff_from(&blank).as_slice()).expect("decodes");
    assert!(stock
        .instruction
        .iter()
        .all(|i| i.notifications.is_none() && i.keyboardmode.is_none()));

    server.act_action(UserAction::Capabilities(&capabilities));
    let mut client = Complete::new(80, 24);
    let received = client.enable_notifications_receive();
    client
        .apply_string(&server.diff_from(&blank))
        .expect("applies");
    let (missed, items) = received.borrow_mut().take();
    assert_eq!((missed, items.len()), (0, 1));
    assert_eq!(items[0].title.clone() + &items[0].body, "missed");
    assert_eq!(client.keyboard_mode().kitty_flags, 5);
    // The user attached and typed: nothing waits any more.
    assert!(server.last_unacknowledged_notification().is_some());
    server.act_action(UserAction::UserByte(&UserByte::new(b"x"[0])));
    assert_eq!(server.last_unacknowledged_notification(), None);
}

/// The sender repeats a diff until it is acknowledged and stops the server if
/// it is not the same each time. So no acknowledgement and no other client may
/// change what a diff between two old states says.
#[test]
fn a_repeated_diff_is_the_same() {
    let capabilities = ClientCapabilities {
        notifications: true,
        ..Default::default()
    };
    let mut server = Complete::new(80, 24);
    server.collect_notifications();
    server.act_action(UserAction::Capabilities(&capabilities));
    server.act(b"\x1b]9;one\x07");
    let first = server.clone();
    server.act(b"\x1b]9;two\x07");
    let second = server.clone();
    let sent = second.diff_from(&first);
    server.notifications_acknowledged(&first);
    assert_eq!(second.diff_from(&first), sent, "after an acknowledgement");

    server.start_new_client();
    server.act_action(UserAction::Capabilities(&capabilities));
    server.notifications_acknowledged(&server.clone());
    server.act(&b"\x1b]9;more\x07".repeat(9));
    assert_eq!(second.diff_from(&first), sent, "after another client");
}

/// A server that sends control characters, too much text, or numbers that
/// go backwards.
#[test]
fn notifications_from_a_hostile_server() {
    let mut client = Complete::new(80, 24);
    let received = client.enable_notifications_receive();
    let message = |last: u64, items: usize| {
        let item = Notification {
            title: "t\x1b]0;x\x07\u{9b}31m".into(),
            body: "b\r\n".repeat(100_000),
        };
        HostMessage {
            instruction: vec![Instruction {
                notifications: Some(Notifications {
                    last: Some(last),
                    item: vec![item; items],
                    delivered: Some(u64::MAX),
                }),
                ..Default::default()
            }],
        }
        .encode_to_vec()
    };
    client.apply_string(&message(1 << 40, 20)).expect("applies");
    let (missed, items) = received.borrow_mut().take();
    assert_eq!((missed, items.len()), (12, 8));
    for n in &items {
        assert_eq!(n.title, "t]0;x31m");
        assert!(n.body.len() <= 512 && !n.body.contains(char::is_control));
    }
    // The same diff again shows nothing.
    client.apply_string(&message(1 << 40, 20)).expect("applies");
    assert_eq!(received.borrow_mut().take(), (0, Default::default()));
    assert!(client.apply_string(&message(5, 1)).is_err());
    assert!(client.apply_string(&message(u64::MAX, 0)).is_err());
    assert!(client.apply_string(&message((1 << 40) + 1, 1)).is_ok());
}
