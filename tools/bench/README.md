# bench

`tools/bench` measures the PLAN.md section 5 performance targets for mosh-rs and for mosh 1.4.0 on the same machine, in the same harness, and prints one table.
With `--netem` (through `tools/bench/netem.sh`, section "netem mode") it measures both over networks shaped by tc netem instead.

```sh
cargo build --release -p mosh -p mosh-tools
target/release/bench [--only NAME] [--hour] [--json] [--rust-dir DIR]
tools/bench/netem.sh OUTDIR [--only NAME] [--profiles P,P...] [--keys N] [--runs N]
```

- mosh-rs is `target/release/mosh-client` and `mosh-server` (the directory of the `bench` binary), or the ones in `--rust-dir DIR`.
- mosh 1.4.0 is `/usr/bin/mosh-client` and `/usr/bin/mosh-server` from apt.
- `--only NAME` runs one metric: `binary_size`, `startup`, `keystroke`, `seq`, `idle_cpu`, `rss`.
- `--hour` makes the `rss` session one hour long instead of five minutes.
- `--json` prints the header and rows as JSON instead of the table.
- Progress goes to stderr, the table to stdout.
  The exit status is 1 if any verdict is FAIL or ERROR.

The header names the machine (cpus, model, architecture, kernel) and the git commit.
The metrics run in the order above, so the long `rss` session is last and shares no time with the latency metrics.

## How a session is run

Like `tests/interop.sh`: `mosh-server new -c 256 -i 127.0.0.1 -p PORT -- sh -c SCRIPT` prints `MOSH CONNECT PORT KEY` and `[mosh-server detached, pid = N]`, and the client is started as `mosh-client 127.0.0.1 PORT` with `MOSH_KEY`, `TERM=xterm-256color` and `LANG=C.UTF-8`.

The client runs on an 80x24 pseudoterminal that `bench` owns, not in tmux.
A reader thread reads the pty master and records the time of every read.
Escape sequences and control characters are removed from what the client wrote, and markers (plain capital letters that never share a screen cell with the text they replace) are searched in what is left.
So "on the screen" means "the client wrote it to its terminal".

Teardown is SIGKILL for the client and then the server, never SIGHUP or SIGTERM: both answer those by sending shutdown packets for seconds, which a later session on the same port would receive.

`bench` uses UDP ports 61400-61499 only, and refuses to start if anything is bound there.
It holds `/tmp/mosh-rs-interop.lock` (the lock `tests/interop.sh` takes) for the whole run, so a bench run and an interop run never share the machine.
`--hour` therefore blocks interop runs for over an hour.

## Metrics and verdicts

Every metric that runs sessions alternates between the two implementations (one C++ run, one Rust run, and so on), or runs both sessions at the same time, so machine noise falls on both.

### binary_size

Bytes of `mosh`, `mosh-client` and `mosh-server`.
The mosh-rs binaries are the static musl ones from `target/<arch>-unknown-linux-musl/release/` when they exist (build them with `scripts/build-release.sh`), else the measured ones; the header says which directory.
Verdict: each under 4,000,000 bytes.
The C++ column is for reference only: those binaries are dynamically linked (protobuf, OpenSSL, ncurses and libstdc++ are not counted) and `/usr/bin/mosh` is a Perl script.

### startup

The server is started first and its shell has printed a marker 300 ms before the clock starts.
The clock starts just before the client is forked, and stops at the first read from the pty that completes the marker, that is, the first frame showing the remote screen.
20 runs per implementation, each with a new server.
Rows: median and p90 to the first frame, and median and p90 to the client's first write of any kind (its terminal setup), which shows the client's own start-up cost.
Verdict, PLAN section 5 as decided for this project: the median to the first frame is no slower than C++ (the same tolerance as `seq`: 5% or 20 ms, whichever is larger), and the median to the first write is under 20 ms.
The first frame cannot be much faster than 250 ms with upstream's timing: the server sends after its send interval, `ceil(SRTT/2)` clamped to 20-250 ms, and SRTT starts at 1000 ms (upstream `transportsender-impl.h`, `network.cc`).

### keystroke

Both sessions run through `udp-impair --delay-ms 150` (300 ms round trip), with `MOSH_PREDICTION_DISPLAY=always` and an interactive `bash --norc` on the server.
Each line starts with `#`, which is echoed and confirmed before measuring (mosh shows no prediction until the server has confirmed one), so Enter only runs a comment.
Then 30 letters are typed, 10 per line, alternating between the implementations.
For each letter: the time from the write of that byte to the pty until the read in which the letter appears, and the number of reads (client writes) in the first 250 ms.
250 ms ends before the server's echo can come back, so those writes are the prediction alone.
Rows: median and p90 latency, the render count, and for information the number of writes in 1200 ms, which includes the redraw when the server's echo confirms the prediction (at 300 ms RTT the prediction is first shown underlined, and the underline is removed on confirmation).
Verdict: median latency under 16 ms (one frame at 60 Hz: "no visible delay") and exactly one write in the first 250 ms for every key.

### seq

`seq 1 100000` on loopback, no proxy: the clock starts with the Enter that starts `seq` and stops when the end marker that follows it has been written by the client.
5 runs per implementation, alternating, each with a new session.
This is screen completion: the time until the marker is on the client's screen, not until any scrollback history (PLAN section 6) has arrived.
The clients are started without any option or variable that requests scrollback.
Verdict: the mosh-rs median is at most the C++ median plus 5% or 20 ms, whichever is larger.
The tolerance exists because the server sends frames at least 20 ms apart (upstream `SEND_INTERVAL_MIN`), so the time is a whole number of frames and two equal implementations differ by a frame from noise alone.

### idle_cpu

One connected session per implementation, both at the same time, each an idle `bash` prompt.
After 5 s of settling, utime + stime of the client and the server process (from `/proc/PID/stat`) over 60 s, as a percentage of one CPU.
The tick count is shown too; one tick is 10 ms, 0.017% of 60 s.
Verdict: under 0.05% (rounds to 0.0%, PLAN's target, and the same bound as `tests/tests/client_e2e.rs`).

### rss

One session per implementation, both at the same time, each running the same workload for 5 minutes (`--hour`: 60 minutes):

- The remote script redraws 22 lines of changing text (a tick counter, the time and random numbers) from the top of the screen every second.
- Every 300 ticks, starting at tick 60, it prints `seq 1 20000`.
- Every 30 s `bench` types `command N` and Enter into the client's terminal; the script reads it and prints it.

The script is `RSS_WORKLOAD` in `unix.rs`.
Every second `bench` checks that all four processes are alive and records VmRSS; at the end the client must still be receiving output.
Rows: VmRSS and VmHWM (peak resident) from `/proc/PID/status` at the end, for client and server, and the highest 1-second VmRSS sample for information.
Verdict: mosh-rs at most the C++ value, for VmRSS and VmHWM.

## netem mode

`bench --netem` compares the two implementations over a network shaped by the kernel (tc netem) instead of loopback or the userspace proxy.
It needs root and is started through `tools/bench/netem.sh`, which builds the network, runs `bench --netem`, and removes everything on exit (a trap, also on errors and Ctrl-C):

```sh
cargo build --release -p mosh -p mosh-tools
tools/bench/netem.sh OUTDIR [--only NAME] [--profiles P,P...] [--keys N] [--runs N]
```

It re-runs itself with sudo; every mosh process, ssh and the launcher run as the invoking user.
OUTDIR gets `table.txt` (the result table), `raw.log` (every sample as a `raw ...` line, the qdiscs and the load average when each profile and metric starts) and `run.txt` (command, date, commit, kernel, CPU, tool versions, load average at start and end).
docs/BENCHMARKS.md holds a published run.

### Network

- Two namespaces, `moshbench-cli` and `moshbench-srv`, joined by two veth pairs: `mbc1`/`mbs1` (10.77.1.1 and 10.77.1.2) carries mosh-rs and `mbc2`/`mbs2` (10.77.2.x) carries mosh 1.4.0.
  Each implementation has its own pair, so the byte counters of a veth belong to one implementation, and two sessions running at the same time do not share a queue.
- The same `netem` qdisc is the root qdisc of all four veth ends, so each direction gets the profile once.
- sshd (no PAM, key login for the invoking user only) listens on 10.77.1.2 and 10.77.2.2 in `moshbench-srv`, for the setup metric.
- mosh-server and the shell run in `moshbench-srv`, mosh-client (or the launcher) in `moshbench-cli`, entered with setns(2) between fork and exec, so the measured pid is the program itself.

### Profiles

| name | netem arguments on each veth end | meaning |
| --- | --- | --- |
| clean | `delay 0ms` | no delay, no loss |
| rtt50 | `delay 25ms` | 50 ms round trip |
| rtt200 | `delay 100ms` | 200 ms round trip |
| rtt200-jitter | `delay 100ms 10ms` | 200 ms round trip, each direction 100 ms ± 10 ms (uniform; netem may reorder packets) |
| rtt100-loss5 | `delay 50ms loss 5%` | 100 ms round trip, 5% loss in each direction |
| rtt300-loss15 | `delay 150ms loss 15%` | 300 ms round trip, 15% loss in each direction |
| rate1mbit | `delay 25ms rate 1mbit` | 50 ms round trip, 1 Mbit/s in each direction (netem's default queue of 1000 packets) |

### Metrics (`--only NAME`)

All of them run for each profile, in this order.

- `setup`: the real launcher (`target/release/mosh` and `/usr/bin/mosh`, each with `--client` and `--server` pointing at its own binaries and `--ssh` at a fixed ssh command line) over ssh into `moshbench-srv`, from the fork to the remote command's first output on the client's terminal.
  It includes ssh's connection and login, so most of it is ssh.
  Default 10 runs per implementation, alternating.
- `keystroke`: keystroke to screen, first with prediction `adaptive` (the default, no `MOSH_PREDICTION_DISPLAY`), then with `MOSH_PREDICTION_DISPLAY=never` (what `--predict=never` sets).
  Both sessions run at the same time; keys alternate between them, and each key is timed from the write to the pty until the read in which the letter appears.
  Lines are started with a confirmed `#` as in the loopback metric.
  After each pair of keys bench waits RTT + 150 ms + a random 0-99 ms, so the echo can come back and keys do not lock to the server's frame timer.
  The letters (`jkwxzJKWXZ`) do not occur in mosh's notification bar.
  Default 100 keys per implementation and mode (`--keys`).
- `burst`: 100000 lines of `seq` (800 kB) from Enter until the marker after it is on the client's screen; one session per implementation, runs alternating.
  Run N prints N000001 to N100000, so no run ends on the same screen as the run before (mosh sends screen differences, so a repeated screen would cost almost nothing).
  For each run also the CPU time of mosh-client and mosh-server (from `/proc/PID/schedstat`, user + system in nanoseconds) and the bytes each veth end sent (`ip -s link`, whole frames), until 1 s after the marker.
  Default 10 runs.
- `stream`: a line every 10 ms (6000 lines, about a minute) in both sessions at the same time; CPU per process and bytes per second in each direction over six 10 s windows, each window a sample.
- `blackout`: both sessions idle for 3 s plus a random 0-3 s, then both pairs get `netem loss 100%` for 10 s.
  5 s in, bench writes the run number into a fifo that each server's shell reads, and the shell prints a marker, which cannot reach the client.
  At 10 s the profile is restored, pair by pair in alternating order, and the time from each restore (when `tc` returns) until the marker is on that client's screen is measured.
  Default 16 runs.
  The result is noisy by design of the protocol: after `ACTIVE_RETRY_TIMEOUT` (10 s) without hearing from the peer, a sender stops resending at frame rate and sends only with its heartbeat every `ACK_INTERVAL` (3 s), so the recovery is set by where the restore falls between heartbeats.
  The random idle time exists because without it every run had the same length, each session met the restore at the same point of its heartbeat cycle every time, and an A/A run (mosh 1.4.0 on both pairs) showed a constant 60 ms difference between the pairs.

`--runs N` replaces the default number of runs of setup, burst and blackout.

### Checking the harness (A/A)

`--rust-dir DIR` works with `--netem` too; with DIR holding links to `/usr/bin/mosh`, `/usr/bin/mosh-client` and `/usr/bin/mosh-server`, both columns are mosh 1.4.0, and every verdict should be "same".
docs/BENCHMARKS.md reports such a run next to the real one.

### Table and verdicts

Each row shows median / p90 for each implementation and the number of samples (mosh-rs + mosh 1.4.0).
The verdict comes from a 95% bootstrap interval (2000 resamples, fixed seed) of the difference of the medians, mosh-rs minus mosh 1.4.0; lower is better for every metric.
It says "same" when the interval contains zero or when the difference is below a floor nobody could notice: 1 ms for keystrokes, 20 ms (one frame) for setup, burst and blackout times, 1 ms of CPU per burst, 0.1% CPU in the stream, 1000 bytes per burst, 100 B/s in the stream.
Otherwise it says "mosh-rs better" or "mosh-rs WORSE".

## Limits

- Two client writes closer together than the reader thread can wake up are read as one, so the render count can only undercount.
- The server's child processes (the shell and the workload) are not counted in CPU or memory; only the `mosh-client` and `mosh-server` processes are.
- With `--rust-dir` pointing at wrapper scripts, the process measured is whatever the wrapper `exec`s; a wrapper that does not `exec` would be measured instead of the client.
