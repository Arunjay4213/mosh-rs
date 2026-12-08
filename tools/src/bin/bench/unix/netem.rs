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
// Ported from: (new; test tooling)

//! `bench --netem DIR`: mosh-rs and mosh 1.4.0 between two network
//! namespaces joined by veth pairs that tc netem shapes, under a matrix of
//! network profiles (tools/bench/README.md, "netem mode").
//!
//! tools/bench/netem.sh builds the namespaces, the veth pairs and an sshd,
//! and runs this as root; every mosh process is started in its namespace
//! as the user who ran sudo. Every sample is printed to stderr as a line
//! starting with `raw `, so the log is the raw data of the run.

use super::*;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use std::os::unix::fs::OpenOptionsExt;

/// The namespaces and devices tools/bench/netem.sh creates.
const CLI_NS: &str = "moshbench-cli";
const SRV_NS: &str = "moshbench-srv";

/// The netem metrics, in the order they run for each profile.
pub const METRICS: [&str; 5] = ["setup", "keystroke", "burst", "stream", "blackout"];

/// A network profile: the netem arguments set on all four veth ends, so
/// each direction gets them once (half the round trip as delay, and the
/// loss and rate in each direction).
struct Profile {
    name: &'static str,
    rtt_ms: u64,
    netem: &'static str,
}

const PROFILES: [Profile; 7] = [
    Profile {
        name: "clean",
        rtt_ms: 0,
        netem: "delay 0ms",
    },
    Profile {
        name: "rtt50",
        rtt_ms: 50,
        netem: "delay 25ms",
    },
    Profile {
        name: "rtt200",
        rtt_ms: 200,
        netem: "delay 100ms",
    },
    Profile {
        name: "rtt200-jitter",
        rtt_ms: 200,
        netem: "delay 100ms 10ms",
    },
    Profile {
        name: "rtt100-loss5",
        rtt_ms: 100,
        netem: "delay 50ms loss 5%",
    },
    Profile {
        name: "rtt300-loss15",
        rtt_ms: 300,
        netem: "delay 150ms loss 15%",
    },
    Profile {
        name: "rate1mbit",
        rtt_ms: 50,
        netem: "delay 25ms rate 1mbit",
    },
];

/// The netem arguments of the blackout.
const BLACKOUT_NETEM: &str = "loss 100%";
const BLACKOUT_SECS: u64 = 10;
/// The server prints the marker this far into the blackout.
const BLACKOUT_TRIGGER_SECS: u64 = 5;

const KEYS: usize = 100;
const BURST_RUNS: usize = 10;
const SETUP_RUNS: usize = 10;
const BLACKOUT_RUNS: usize = 16;
const STREAM_WINDOWS: u64 = 6;
const STREAM_WINDOW_SECS: u64 = 10;

/// Typed letters: none of them is in mosh's notification bar ("Last
/// contact", "Connecting...", "[To quit: Ctrl-^ .]", "UDP port"), so a bar
/// drawn while waiting cannot be mistaken for the echo.
const LETTERS: &[u8; 10] = b"jkwxzJKWXZ";

/// Prints `mark N` for the run number in `$n`: eight copies of the letter
/// for N (see `mark`).
const SH_MARK: &str =
    "l=$(printf \"\\\\$(printf %03o $((65 + n % 20)))\"); echo \"$l$l$l$l$l$l$l$l\"";

/// The end marker of run `n`: eight copies of one letter, A to T, different
/// for consecutive runs. mosh redraws only the cells that changed, so a
/// marker like `DONE4` printed where `DONE3` was would reach the client's
/// terminal as a lone `4`; with this one every cell changes and the whole
/// marker is written. The notification bar never holds a letter eight
/// times in a row.
fn mark(n: usize) -> String {
    char::from(b'A' + (n % 20) as u8).to_string().repeat(8)
}

/// Time limit for anything that crosses the network once.
const LIMIT: Duration = Duration::from_secs(60);

/// Differences smaller than these are "same" even when the bootstrap
/// interval excludes zero: below them nobody can tell the difference.
const FLOOR_MS: f64 = 1.0;
/// One frame: the server sends frames at least 20 ms apart.
const FLOOR_FRAME_MS: f64 = 20.0;
const FLOOR_CPU_MS: f64 = 1.0;
const FLOOR_CPU_PCT: f64 = 0.1;
const FLOOR_BYTES: f64 = 1000.0;
const FLOOR_RATE: f64 = 100.0;

/// The names accepted by `--profiles`.
pub fn profile_names() -> Vec<&'static str> {
    PROFILES.iter().map(|p| p.name).collect()
}

/// The server address of veth pair `pair` (1 is mosh-rs, 2 mosh 1.4.0).
pub fn server_addr(pair: usize) -> String {
    format!("10.77.{pair}.2")
}

/// The options of a netem run.
pub struct Opts {
    /// Profile names; empty means all.
    pub profiles: Vec<String>,
    /// Keys per implementation, profile and prediction mode.
    pub keys: usize,
    /// Runs of setup, burst and blackout instead of their defaults.
    pub runs: Option<usize>,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts {
            profiles: Vec::new(),
            keys: KEYS,
            runs: None,
        }
    }
}

impl Opts {
    /// One line for the header.
    pub fn describe(&self) -> String {
        let p = if self.profiles.is_empty() {
            profile_names().join(",")
        } else {
            self.profiles.join(",")
        };
        let r = |d: usize| self.runs.unwrap_or(d);
        format!(
            "profiles {p}; keys {} per cell; runs setup {}, burst {}, blackout {}; stream {} s",
            self.keys,
            r(SETUP_RUNS),
            r(BURST_RUNS),
            r(BLACKOUT_RUNS),
            STREAM_WINDOWS * STREAM_WINDOW_SECS
        )
    }
}

/// The namespaces, and the user every mosh process runs as.
pub struct Netem {
    dir: PathBuf,
    cli: File,
    srv: File,
    uid: u32,
    gid: u32,
    user: String,
    home: String,
    sshd_pid: String,
}

impl Netem {
    /// Opens the namespaces netem.sh made; `dir` is its scratch directory
    /// (ssh key, sshd pid file).
    pub fn open(dir: &Path) -> Result<Netem, String> {
        let ns = |n: &str| {
            File::open(format!("/run/netns/{n}"))
                .map_err(|e| format!("/run/netns/{n}: {e} (run tools/bench/netem.sh)"))
        };
        let id = |v: &str| -> Result<u32, String> {
            std::env::var(v)
                .ok()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| format!("{v} is not set (run tools/bench/netem.sh)"))
        };
        let uid = id("SUDO_UID")?;
        let passwd = fs::read_to_string("/etc/passwd").map_err(|e| format!("/etc/passwd: {e}"))?;
        let entry: Vec<&str> = passwd
            .lines()
            .map(|l| l.split(':').collect::<Vec<_>>())
            .find(|f| f.len() > 5 && f[2] == uid.to_string())
            .ok_or_else(|| format!("uid {uid} is not in /etc/passwd"))?;
        let sshd_pid = fs::read_to_string(dir.join("sshd.pid"))
            .map_err(|e| format!("{}/sshd.pid: {e}", dir.display()))?
            .trim()
            .to_string();
        Ok(Netem {
            dir: dir.to_path_buf(),
            cli: ns(CLI_NS)?,
            srv: ns(SRV_NS)?,
            uid,
            gid: id("SUDO_GID")?,
            user: entry[0].to_string(),
            home: entry[5].to_string(),
            sshd_pid,
        })
    }

    /// Makes `cmd` start in the server's or the client's namespace, as the
    /// user who ran sudo.
    pub fn enter(&self, cmd: &mut Command, server: bool) {
        let fd = if server { &self.srv } else { &self.cli }.as_raw_fd();
        let (uid, gid) = (self.uid, self.gid);
        cmd.env("HOME", &self.home)
            .env("USER", &self.user)
            .env("LOGNAME", &self.user);
        // SAFETY: only async-signal-safe system calls between fork and
        // exec; `fd` stays open because `self` outlives the spawn.
        unsafe {
            cmd.pre_exec(move || {
                if setns_net(fd) != 0
                    || libc::setgroups(0, std::ptr::null()) != 0
                    || libc::setgid(gid) != 0
                    || libc::setuid(uid) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    /// Kills every process left in the namespaces except sshd: the servers
    /// that launcher sessions started over ssh, and anything a failed
    /// metric left behind.
    fn sweep(&self) {
        for ns in [CLI_NS, SRV_NS] {
            for pid in command_line("ip", &["netns", "pids", ns]).split_whitespace() {
                if pid != self.sshd_pid {
                    if let Ok(p) = pid.parse() {
                        kill(p);
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn setns_net(fd: i32) -> i32 {
    // SAFETY: setns(2) on a namespace descriptor; called after fork.
    unsafe { libc::setns(fd, libc::CLONE_NEWNET) }
}

#[cfg(not(target_os = "linux"))]
fn setns_net(_fd: i32) -> i32 {
    // Network namespaces are Linux only; netem.sh cannot run elsewhere.
    -1
}

// ---- tc, counters, CPU.

fn run_cmd(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .map_err(|e| format!("run {cmd}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{cmd} {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Sets `netem ARGS` as the root qdisc of both ends of veth `pair`.
fn set_qdisc(pair: usize, args: &str) -> Result<(), String> {
    for (ns, dev) in [
        (CLI_NS, format!("mbc{pair}")),
        (SRV_NS, format!("mbs{pair}")),
    ] {
        let mut a = vec!["-n", ns, "qdisc", "replace", "dev", &dev, "root", "netem"];
        a.extend(args.split_whitespace());
        run_cmd("tc", &a)?;
    }
    Ok(())
}

/// Bytes and packets sent by the client side and by the server side of
/// veth `pair` (`ip -s link`: whole frames, after netem dropped what it
/// drops): `[[client bytes, packets], [server bytes, packets]]`.
fn tx_counts(pair: usize) -> Result<[[u64; 2]; 2], String> {
    let one = |ns: &str, dev: String| -> Result<[u64; 2], String> {
        let out = run_cmd("ip", &["-n", ns, "-s", "link", "show", "dev", &dev])?;
        let mut lines = out.lines();
        let v: Vec<u64> = lines
            .find(|l| l.trim_start().starts_with("TX:"))
            .and_then(|_| lines.next())
            .map(|l| {
                l.split_whitespace()
                    .filter_map(|v| v.parse().ok())
                    .collect()
            })
            .unwrap_or_default();
        match v[..] {
            [bytes, packets, ..] => Ok([bytes, packets]),
            _ => Err(format!("no TX counters in ip -s link for {dev}")),
        }
    };
    Ok([
        one(CLI_NS, format!("mbc{pair}"))?,
        one(SRV_NS, format!("mbs{pair}"))?,
    ])
}

/// CPU time of `pid` in ns (user + system, from /proc/PID/schedstat,
/// which counts in nanoseconds rather than 10 ms ticks).
fn cpu_ns(pid: i32) -> Result<u64, String> {
    fs::read_to_string(format!("/proc/{pid}/schedstat"))
        .ok()
        .and_then(|s| s.split_whitespace().next().and_then(|v| v.parse().ok()))
        .ok_or_else(|| format!("no /proc/{pid}/schedstat"))
}

/// CPU of the client and the server, and the bytes and packets each side
/// sent; index 0 is the client, 1 the server.
struct Counters {
    cpu: [u64; 2],
    bytes: [u64; 2],
    packets: [u64; 2],
    at: Instant,
}

fn counters(s: &Session, pair: usize) -> Result<Counters, String> {
    let [c, v] = tx_counts(pair)?;
    Ok(Counters {
        cpu: [cpu_ns(s.client.pid())?, cpu_ns(s.server_pid)?],
        bytes: [c[0], v[0]],
        packets: [c[1], v[1]],
        at: Instant::now(),
    })
}

fn tag(imp: &Imp) -> String {
    imp.label.replace(' ', "-")
}

// ---- Statistics.

fn median(v: &[f64]) -> f64 {
    percentile(v, 50.0)
}

/// 95% bootstrap interval of median(rs) - median(cxx), with a fixed seed
/// so the same samples always give the same interval.
fn bootstrap(rs: &[f64], cx: &[f64]) -> (f64, f64) {
    let mut rng = StdRng::seed_from_u64(1);
    let mut d: Vec<f64> = (0..2000)
        .map(|_| {
            let pick = |v: &[f64], rng: &mut StdRng| -> Vec<f64> {
                (0..v.len())
                    .map(|_| v[rng.random_range(0..v.len())])
                    .collect()
            };
            let a = pick(rs, &mut rng);
            let b = pick(cx, &mut rng);
            median(&a) - median(&b)
        })
        .collect();
    d.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (d[49], d[1949])
}

/// "same" when the interval holds zero or the difference is under
/// `floor`; otherwise which one is better (lower is better everywhere).
fn verdict(rs: &[f64], cx: &[f64], floor: f64) -> String {
    let d = median(rs) - median(cx);
    let (lo, hi) = bootstrap(rs, cx);
    let word = if (lo <= 0.0 && hi >= 0.0) || d.abs() < floor {
        "same"
    } else if d < 0.0 {
        "mosh-rs better"
    } else {
        "mosh-rs WORSE"
    };
    format!(
        "{word} (diff {}, 95% CI {}..{})",
        num_signed(d),
        num_signed(lo),
        num_signed(hi)
    )
}

fn num(v: f64) -> String {
    let a = v.abs();
    if a >= 1000.0 {
        format!("{v:.0}")
    } else if a >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

fn num_signed(v: f64) -> String {
    if v >= 0.0 {
        format!("+{}", num(v))
    } else {
        num(v)
    }
}

/// One result row: median and p90 of each implementation, and the verdict.
fn stat_row(name: String, unit: &str, s: &[Vec<f64>], floor: f64) -> Row {
    let cell = |v: &[f64]| format!("{} / {} {unit}", num(median(v)), num(percentile(v, 90.0)));
    row(
        &name,
        &format!("{}+{}", s[0].len(), s[1].len()),
        cell(&s[0]),
        cell(&s[1]),
        &verdict(&s[0], &s[1], floor),
    )
}

// ---- The run.

/// Runs the selected metrics under each selected profile.
pub fn run(
    netem: &Netem,
    imps: &[&Imp],
    ports: &mut Ports,
    only: Option<&str>,
    opts: &Opts,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut rng = StdRng::seed_from_u64(2);
    for p in &PROFILES {
        if !opts.profiles.is_empty() && !opts.profiles.iter().any(|n| n == p.name) {
            continue;
        }
        eprintln!(
            "== profile {}: netem {} on every veth end (load {})",
            p.name,
            p.netem,
            loadavg()
        );
        let set = (1..=imps.len()).try_for_each(|pair| set_qdisc(pair, p.netem));
        if let Err(e) = set {
            rows.push(row(p.name, "-", e, "-".into(), "ERROR"));
            continue;
        }
        for ns in [CLI_NS, SRV_NS] {
            for l in command_line("tc", &["-n", ns, "qdisc", "show"]).lines() {
                eprintln!("raw qdisc profile={} ns={ns} {l}", p.name);
            }
        }
        for m in METRICS {
            if only.is_some_and(|o| o != m) {
                continue;
            }
            eprintln!("== {} {m} (load {})", p.name, loadavg());
            let runs = |d: usize| opts.runs.unwrap_or(d);
            let result = match m {
                "setup" => setup(netem, imps, p, runs(SETUP_RUNS)),
                "keystroke" => {
                    keystroke(imps, ports, p, "adaptive", opts.keys, &mut rng).and_then(|mut a| {
                        let b = keystroke(imps, ports, p, "never", opts.keys, &mut rng)?;
                        a.extend(b);
                        Ok(a)
                    })
                }
                "burst" => burst(imps, ports, p, runs(BURST_RUNS)),
                "stream" => stream(imps, ports, p),
                "blackout" => blackout(netem, imps, ports, p, runs(BLACKOUT_RUNS), &mut rng),
                _ => unreachable!(),
            };
            netem.sweep();
            match result {
                Ok(mut r) => rows.append(&mut r),
                Err(e) => {
                    eprintln!("bench: {} {m}: {e}", p.name);
                    rows.push(row(&format!("{} {m}", p.name), "-", e, "-".into(), "ERROR"));
                }
            }
        }
    }
    rows
}

/// Implementation order for run `r`: alternating, so neither is always
/// first.
fn order(r: usize) -> [usize; 2] {
    if r.is_multiple_of(2) {
        [0, 1]
    } else {
        [1, 0]
    }
}

/// `exec bash -c SCRIPT` for `sh -c`.
fn bash(script: &str) -> String {
    format!("exec bash -c '{}'", script.replace('\'', "'\\''"))
}

/// The real launcher over ssh to the server namespace, until the remote
/// command's first output is on the client's terminal.
fn setup(netem: &Netem, imps: &[&Imp], p: &Profile, runs: usize) -> Result<Vec<Row>, String> {
    const MARK: &str = "SETUPMARK";
    let key = netem.dir.join("id_ed25519");
    let ssh = format!(
        "ssh -F /dev/null -i {} -o IdentitiesOnly=yes -o StrictHostKeyChecking=no \
         -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR",
        key.display()
    );
    let mut t: Vec<Vec<f64>> = vec![Vec::new(); imps.len()];
    for r in 0..runs {
        for i in order(r) {
            let imp = imps[i];
            let mut cmd = Command::new(&imp.launcher);
            cmd.arg(format!("--client={}", imp.client.display()))
                .arg(format!("--server={}", imp.server.display()))
                .arg(format!("--ssh={ssh}"))
                .arg(format!("{}@{}", netem.user, imp.addr))
                .args(["--", "sh", "-c", &format!("echo {MARK}; exec sleep 100000")])
                .env("TERM", "xterm-256color")
                .env("LANG", "C.UTF-8")
                .env_remove("MOSH_PREDICTION_DISPLAY");
            netem.enter(&mut cmd, false);
            let (mut c, t0) = Client::spawn_command(cmd, false)?;
            let res = c.wait_for(MARK, 0, LIMIT);
            // The launcher's session: the launcher or the client it
            // became, and ssh if it is still there; then the server.
            kill(-c.pid());
            drop(c);
            netem.sweep();
            let v = ms(res.map_err(|e| format!("{}: {e}", imp.label))? - t0);
            eprintln!(
                "raw setup profile={} impl={} run={r} ms={v:.3}",
                p.name,
                tag(imp)
            );
            t[i].push(v);
            sleep(Duration::from_millis(500));
        }
    }
    Ok(vec![stat_row(
        format!("{} setup: mosh launcher to first frame", p.name),
        "ms",
        &t,
        FLOOR_FRAME_MS,
    )])
}

/// Keystroke to screen with prediction `adaptive` (the default) or
/// `never`. Like the loopback keystroke metric, each line starts with a
/// confirmed `#` so Enter only runs a comment; the implementations take
/// turns key by key.
fn keystroke(
    imps: &[&Imp],
    ports: &mut Ports,
    p: &Profile,
    predict: &str,
    keys: usize,
    rng: &mut StdRng,
) -> Result<Vec<Row>, String> {
    let script = "echo KEYREADY; export PS1='$ '; exec bash --norc --noprofile -i";
    let env: Vec<(&str, &str)> = match predict {
        "never" => vec![("MOSH_PREDICTION_DISPLAY", "never")],
        _ => Vec::new(),
    };
    let mut sessions = Vec::new();
    for imp in imps {
        let mut s = session(imp, ports, script, &env, None, false)?;
        s.client.wait_for("KEYREADY", 0, LIMIT)?;
        s.client.wait_for("$ ", 0, LIMIT)?;
        sessions.push(s);
    }
    // Long enough for the echo of the `#` to confirm the new epoch.
    let settle = Duration::from_millis((4 * p.rtt_ms).max(1500));
    let new_line = |sessions: &mut Vec<Session>| -> Result<(), String> {
        for s in sessions.iter_mut() {
            let (_, from) = s.client.type_bytes(b"#")?;
            s.client.wait_for("#", from, LIMIT)?;
        }
        sleep(settle);
        Ok(())
    };
    sleep(Duration::from_millis(1000));
    new_line(&mut sessions)?;
    let mut lat: Vec<Vec<f64>> = vec![Vec::new(); imps.len()];
    for k in 0..keys {
        if k > 0 && k.is_multiple_of(LETTERS.len()) {
            for s in sessions.iter_mut() {
                s.client.type_bytes(b"\r")?;
            }
            sleep(settle);
            new_line(&mut sessions)?;
        }
        let c = LETTERS[k % LETTERS.len()];
        for i in order(k) {
            let s = &mut sessions[i];
            let (t0, from) = s.client.type_bytes(&[c])?;
            let t = s
                .client
                .wait_for(&(c as char).to_string(), from, LIMIT)
                .map_err(|e| format!("{}: {e}", imps[i].label))?;
            let v = ms(t - t0);
            eprintln!(
                "raw keystroke profile={} predict={predict} impl={} key={k} ms={v:.3}",
                p.name,
                tag(imps[i])
            );
            lat[i].push(v);
        }
        // Typing pace: the echo of this key has time to come back, and
        // the random part keeps keys from locking to the frame timer.
        sleep(Duration::from_millis(
            p.rtt_ms + 150 + rng.random_range(0..100u64),
        ));
    }
    Ok(vec![stat_row(
        format!("{} keystroke, predict={predict}", p.name),
        "ms",
        &lat,
        FLOOR_MS,
    )])
}

/// 100000 lines of `seq` (800 kB) from Enter until the marker after it is
/// on the client's screen, with the CPU and bytes of each run. Run N
/// prints N000001 to N100000, so no run ends on the screen the run before
/// left. One session per implementation; the runs alternate.
fn burst(imps: &[&Imp], ports: &mut Ports, p: &Profile, runs: usize) -> Result<Vec<Row>, String> {
    let script = format!(
        "echo BURSTREADY; n=0; while read -r x; do n=$((n+1)); \
         seq $((n*1000000+1)) $((n*1000000+100000)); {SH_MARK}; done"
    );
    let mut sessions = Vec::new();
    for imp in imps {
        let mut s = session(imp, ports, &script, &[], None, false)?;
        s.client.wait_for("BURSTREADY", 0, LIMIT)?;
        sessions.push(s);
    }
    sleep(Duration::from_millis(1000));
    // [what][implementation][run]: time, client CPU, server CPU, bytes
    // server to client, bytes client to server.
    let mut v: Vec<Vec<Vec<f64>>> = vec![vec![Vec::new(); imps.len()]; 5];
    for r in 0..runs {
        for i in order(r) {
            let s = &mut sessions[i];
            let a = counters(s, i + 1)?;
            let (t0, from) = s.client.type_bytes(b"\r")?;
            let t = s
                .client
                .wait_for(&mark(r + 1), from, Duration::from_secs(300))
                .map_err(|e| format!("{}: {e}", imps[i].label))?;
            // The acknowledgements after the last frame belong to the run.
            sleep(Duration::from_millis(1000));
            let b = counters(s, i + 1)?;
            let x = [
                ms(t - t0),
                (b.cpu[0] - a.cpu[0]) as f64 / 1e6,
                (b.cpu[1] - a.cpu[1]) as f64 / 1e6,
                (b.bytes[1] - a.bytes[1]) as f64,
                (b.bytes[0] - a.bytes[0]) as f64,
            ];
            eprintln!(
                "raw burst profile={} impl={} run={r} ms={:.3} client_cpu_ms={:.3} server_cpu_ms={:.3} bytes_s2c={} bytes_c2s={} packets_s2c={} packets_c2s={}",
                p.name,
                tag(imps[i]),
                x[0],
                x[1],
                x[2],
                x[3],
                x[4],
                b.packets[1] - a.packets[1],
                b.packets[0] - a.packets[0]
            );
            for (w, val) in x.iter().enumerate() {
                v[w][i].push(*val);
            }
            sleep(Duration::from_millis(500));
        }
    }
    let n = p.name;
    Ok(vec![
        stat_row(
            format!("{n} burst: 100000 lines until on screen"),
            "ms",
            &v[0],
            FLOOR_FRAME_MS,
        ),
        stat_row(format!("{n} burst: client CPU"), "ms", &v[1], FLOOR_CPU_MS),
        stat_row(format!("{n} burst: server CPU"), "ms", &v[2], FLOOR_CPU_MS),
        stat_row(
            format!("{n} burst: bytes server to client"),
            "B",
            &v[3],
            FLOOR_BYTES,
        ),
        stat_row(
            format!("{n} burst: bytes client to server"),
            "B",
            &v[4],
            FLOOR_BYTES,
        ),
    ])
}

/// A line every 10 ms for a minute, both implementations at the same time
/// on their own veth pairs. CPU and bytes per 10 s window are the samples.
fn stream(imps: &[&Imp], ports: &mut Ports, p: &Profile) -> Result<Vec<Row>, String> {
    // read -t on a fifo nobody writes: a 10 ms sleep without a fork.
    let script = bash(
        "f=$(mktemp -u); mkfifo \"$f\"; exec 3<>\"$f\"; rm \"$f\"; echo STREAMREADY; read -r x; \
         i=0; while [ $i -lt 6000 ]; do i=$((i+1)); printf \"stream line %d %s\\n\" $i $EPOCHREALTIME; \
         read -r -t 0.01 -u 3 y; done; echo STREAMDONE; exec sleep 100000",
    );
    let mut sessions = Vec::new();
    for imp in imps {
        let mut s = session(imp, ports, &script, &[], None, true)?;
        s.client.wait_for("STREAMREADY", 0, LIMIT)?;
        sessions.push(s);
    }
    sleep(Duration::from_millis(1000));
    let start = Instant::now();
    let mut last = Vec::new();
    for (i, s) in sessions.iter_mut().enumerate() {
        s.client.type_bytes(b"\r")?;
        last.push(counters(s, i + 1)?);
    }
    // [what][implementation][window]: client CPU %, server CPU %, bytes/s
    // server to client, bytes/s client to server.
    let mut v: Vec<Vec<Vec<f64>>> = vec![vec![Vec::new(); imps.len()]; 4];
    for w in 1..=STREAM_WINDOWS {
        let until = start + Duration::from_secs(w * STREAM_WINDOW_SECS);
        sleep(until.saturating_duration_since(Instant::now()));
        for (i, s) in sessions.iter().enumerate() {
            let b = counters(s, i + 1)?;
            let a = &last[i];
            let secs = (b.at - a.at).as_secs_f64();
            let x = [
                (b.cpu[0] - a.cpu[0]) as f64 / 1e9 / secs * 100.0,
                (b.cpu[1] - a.cpu[1]) as f64 / 1e9 / secs * 100.0,
                (b.bytes[1] - a.bytes[1]) as f64 / secs,
                (b.bytes[0] - a.bytes[0]) as f64 / secs,
            ];
            eprintln!(
                "raw stream profile={} impl={} window={w} secs={secs:.3} client_cpu_pct={:.3} server_cpu_pct={:.3} bps_s2c={:.0} bps_c2s={:.0} packets_s2c={} packets_c2s={}",
                p.name,
                tag(imps[i]),
                x[0],
                x[1],
                x[2],
                x[3],
                b.packets[1] - a.packets[1],
                b.packets[0] - a.packets[0]
            );
            for (k, val) in x.iter().enumerate() {
                v[k][i].push(*val);
            }
            last[i] = b;
        }
    }
    for (i, s) in sessions.iter_mut().enumerate() {
        let t = s
            .client
            .wait_for("STREAMDONE", 0, LIMIT)
            .map_err(|e| format!("{}: {e}", imps[i].label))?;
        eprintln!(
            "raw stream profile={} impl={} done_on_screen_s={:.3}",
            p.name,
            tag(imps[i]),
            (t - start).as_secs_f64()
        );
    }
    let n = p.name;
    Ok(vec![
        stat_row(format!("{n} stream: client CPU"), "%", &v[0], FLOOR_CPU_PCT),
        stat_row(format!("{n} stream: server CPU"), "%", &v[1], FLOOR_CPU_PCT),
        stat_row(
            format!("{n} stream: server to client"),
            "B/s",
            &v[2],
            FLOOR_RATE,
        ),
        stat_row(
            format!("{n} stream: client to server"),
            "B/s",
            &v[3],
            FLOOR_RATE,
        ),
    ])
}

/// 100% loss on both pairs for BLACKOUT_SECS; halfway through, each
/// server prints a marker (bench writes the run number into a fifo its
/// shell reads). Then the profile is restored and the clock runs from the
/// restore of each pair until its marker is on the client's screen.
fn blackout(
    netem: &Netem,
    imps: &[&Imp],
    ports: &mut Ports,
    p: &Profile,
    runs: usize,
    rng: &mut StdRng,
) -> Result<Vec<Row>, String> {
    let mut sessions = Vec::new();
    let mut fifos = Vec::new();
    for (i, imp) in imps.iter().enumerate() {
        let fifo = netem.dir.join(format!("blackout{}.fifo", i + 1));
        let _ = fs::remove_file(&fifo);
        let c =
            std::ffi::CString::new(fifo.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: mkfifo and chown on a NUL-terminated path we own.
        if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } != 0
            || unsafe { libc::chown(c.as_ptr(), netem.uid, netem.gid) } != 0
        {
            return Err(format!(
                "mkfifo {}: {}",
                fifo.display(),
                std::io::Error::last_os_error()
            ));
        }
        let script = format!(
            "echo BOREADY; while :; do read -r n < {} && {{ {SH_MARK}; }}; done",
            fifo.display()
        );
        let mut s = session(imp, ports, &script, &[], None, false)?;
        s.client.wait_for("BOREADY", 0, LIMIT)?;
        sessions.push(s);
        fifos.push(fifo);
    }
    let mut t: Vec<Vec<f64>> = vec![Vec::new(); imps.len()];
    for r in 0..runs {
        // The random part puts the restore at a random point of each
        // session's retry timers. Without it every run has the same length,
        // each session meets the restore at the same phase every time, and
        // an A/A run (1.4.0 on both pairs) differed by 60 ms.
        sleep(Duration::from_millis(3000 + rng.random_range(0..3000u64)));
        let froms: Vec<usize> = sessions
            .iter()
            .map(|s| s.client.log.lock().unwrap().text.len())
            .collect();
        let begin = Instant::now();
        for pair in 1..=imps.len() {
            set_qdisc(pair, BLACKOUT_NETEM)?;
        }
        sleep(Duration::from_secs(BLACKOUT_TRIGGER_SECS));
        for f in &fifos {
            // Non-blocking: fails at once if the shell is not reading.
            OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(f)
                .and_then(|mut w| w.write_all(format!("{r}\n").as_bytes()))
                .map_err(|e| format!("write {}: {e}", f.display()))?;
        }
        sleep(
            (begin + Duration::from_secs(BLACKOUT_SECS)).saturating_duration_since(Instant::now()),
        );
        let mut restored = vec![begin; imps.len()];
        for i in order(r) {
            set_qdisc(i + 1, p.netem)?;
            restored[i] = Instant::now();
        }
        for (i, s) in sessions.iter_mut().enumerate() {
            let seen = s
                .client
                .wait_for(&mark(r), froms[i], LIMIT)
                .map_err(|e| format!("{}: {e}", imps[i].label))?;
            let v = ms(seen.saturating_duration_since(restored[i]));
            eprintln!(
                "raw blackout profile={} impl={} run={r} ms={v:.3}",
                p.name,
                tag(imps[i])
            );
            t[i].push(v);
        }
    }
    for f in &fifos {
        let _ = fs::remove_file(f);
    }
    Ok(vec![stat_row(
        format!("{} blackout {BLACKOUT_SECS} s: restore to screen", p.name),
        "ms",
        &t,
        FLOOR_FRAME_MS,
    )])
}
