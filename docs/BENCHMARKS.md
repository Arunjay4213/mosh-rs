# Benchmarks: mosh-rs and mosh 1.4.0 over impaired networks

This page compares mosh-rs with the C++ mosh 1.4.0 (the Ubuntu 24.04 package) over networks shaped by the Linux kernel (tc netem).
Every number comes from one recorded run whose command, machine, commit and raw output are in [docs/benchmarks/](benchmarks/).
The loopback targets of PLAN.md section 5 (idle CPU, memory, binary size, startup, keystroke at 300 ms RTT through the userspace proxy, `seq` on loopback) are in the README's [Performance](../README.md#performance) section and are not repeated here.

The run measured mosh-rs v0.1.4, and where the text says so, the build after its compressor was replaced.
Version 0.2.0 changes when packets are sent ([PLAN.md](../PLAN.md) section 13.5) and is measured in [COMPARISON.md](COMPARISON.md).

## Summary

- Typing feels the same.
  With prediction (the default), a key is on screen in about 0.1 ms in both at every round trip time from 50 ms up, including 15% loss.
  Without prediction it takes one round trip plus a few ms in both; mosh-rs is 0.2 ms faster in six of the seven profiles, which is below anything a person can notice and is counted as "same".
- Output and recovery take the same time.
  A 100000-line burst finishes on screen at the same time in every profile, and recovery after a 10 s blackout is the same (it is set by mosh's 3 s heartbeat, see below).
- mosh-rs uses less CPU, but the absolute numbers are small for both.
  On a steady stream of output, mosh-server uses 19-30% less CPU in the four profiles up to 100 ms RTT (for example 0.90% against 1.28% of one core on clean), and is the same at 200 ms RTT and above.
  mosh-client uses 16-26% less in every profile, but that is at most 0.13% of a core, so most of those rows count as "same".
  During a burst, mosh-server is the same or 7-24 ms (5-22%) cheaper per burst.
- The `mosh` launcher is about 66 ms faster per connection.
  The difference is the same at every round trip time, so it is a local cost, not a round trip: `/usr/bin/mosh` is a Perl script that takes about 31 ms to start on this machine (mosh-rs's launcher: 1 ms), and a 1.4.0 connection starts Perl twice (the launcher, and the launcher again as ssh's `--fake-proxy` ProxyCommand).
  The verdict is "better" at clean, rtt50 and rtt200; at rtt200-jitter and rate1mbit the difference is the same 65-69 ms but the interval touches zero, and under loss ssh's retransmissions drown it.
- mosh-rs v0.1.4 sends 4-5% more bytes from server to client when the screen scrolls continuously.
  About three quarters of that is upstream behavior that mosh-rs ports on purpose: mosh master (decd9b7) added OSC 8 hyperlink support, which writes a 7-byte "no hyperlink" sequence into every frame that scrolls, and mosh 1.4.0 does not have that code; C++ mosh master measured the same way sends 3.7% more than 1.4.0.
  The remaining 2-3 bytes per packet (about 1.3%) were v0.1.4's compressor: the pure-Rust zlib-rs compresses the same frames 2.7 bytes larger than zlib.
  mosh-rs now uses the C zlib, its frames are byte-identical to upstream's, and it sends the same bytes per packet as C++ master.
  See [Where mosh-rs is worse or no better](#where-mosh-rs-is-worse-or-no-better).

## Method

### Machine and versions

From `run.txt` of the run:

```text
command: tools/bench/netem.sh docs/benchmarks/netem-2026-12-08 
date:    2026-12-08T17:31:59Z
commit:  c1e28f4bb31ad176480395377a840c9cb56203e4
kernel:  Linux 7.0.0-1018-aws #19~24.04.1-Ubuntu SMP PREEMPT Thu Nov 12 17:51:09 UTC 2026 aarch64
cpu:     Neoverse-V1 x 8
memory:  30 GiB
tools:   tc utility, iproute2-6.1.0, libbpf 1.3.0, OpenSSH_9.6p1 Ubuntu-3ubuntu13.20, OpenSSL 3.0.13 30 Jan 2024
mosh:    mosh-client (mosh 1.4.0) [build mosh 1.4.0]
load at start: 5.55 2.98 2.57
load at end: 7.77 7.19 6.29
bench exit status: 0
```

- mosh-rs: v0.1.4 (main at 150d322), built with `cargo build --release -p mosh -p mosh-tools`.
  The commit in `run.txt` (c1e28f4) is that tree plus the harness, which only touches `tools/`; it was later rebased onto a newer main and landed as the commit that added this page.
  The header line "with uncommitted changes" in `table.txt` refers to the output directory itself, which was not committed yet.
- mosh 1.4.0: `/usr/bin/mosh`, `/usr/bin/mosh-client`, `/usr/bin/mosh-server` from the Ubuntu 24.04 package (package version `1.4.0-1ubuntu3`), dynamically linked against the system protobuf, OpenSSL and zlib.
- Other agents and docker jobs of unrelated projects shared the machine during the run.
  The 1-minute load average was between 1 and 8: 5.5 at the very start, 1-4 during the first four profiles, 5-8 during the last three (`raw.log` records it before every profile and metric).
  The two implementations alternate run by run or key by key, so this load adds noise to both rather than favouring one, and the A/A check below was run in the same conditions.

### Network

`tools/bench/netem.sh` creates two network namespaces, `moshbench-cli` and `moshbench-srv`, joined by one veth pair per implementation (mosh-rs on 10.77.1.0/24, mosh 1.4.0 on 10.77.2.0/24), and sets the same `netem` qdisc as the root qdisc of all four veth ends, so each direction gets the profile once.
mosh-server and its shell run in `moshbench-srv`, mosh-client (or the `mosh` launcher) runs in `moshbench-cli` on a pseudoterminal owned by the harness, and sshd runs in `moshbench-srv` for the launcher test.
Every mosh process runs as the normal user; only the harness runs as root, to enter the namespaces and change qdiscs.

| profile | netem arguments on each veth end | meaning |
| --- | --- | --- |
| clean | `delay 0ms` | no delay, no loss |
| rtt50 | `delay 25ms` | 50 ms round trip |
| rtt200 | `delay 100ms` | 200 ms round trip |
| rtt200-jitter | `delay 100ms 10ms` | 200 ms round trip, each direction 100 ± 10 ms (netem may reorder) |
| rtt100-loss5 | `delay 50ms loss 5%` | 100 ms round trip, 5% loss in each direction |
| rtt300-loss15 | `delay 150ms loss 15%` | 300 ms round trip, 15% loss in each direction |
| rate1mbit | `delay 25ms rate 1mbit` | 50 ms round trip, 1 Mbit/s in each direction |

### Metrics

[tools/bench/README.md](../tools/bench/README.md#netem-mode) describes each one exactly; in short:

- **setup**: the real `mosh` launcher (`target/release/mosh` or `/usr/bin/mosh`, each with `--client` and `--server` set to its own binaries) over ssh into the server namespace, from the fork until the remote command's first output is on the client's terminal; 10 runs each.
- **keystroke**: time from writing a key to the client's pty until the letter appears in what the client writes to its terminal; 100 keys per implementation, profile and prediction mode, the two sessions taking turns key by key, with prediction `adaptive` (the default) and `never` (`MOSH_PREDICTION_DISPLAY=never`, what `--predict=never` sets).
- **burst**: 100000 lines of `seq` (800 kB, different numbers each run) from Enter until the end marker is on the client's screen, with the CPU time of mosh-client and mosh-server (`/proc/PID/schedstat`, user + system) and the bytes each side put on the veth (`ip -s link`, whole frames); 10 runs each, alternating.
- **stream**: one line every 10 ms for a minute, both sessions at the same time on their own veth pairs; CPU and bytes per 10 s window, six windows each.
- **blackout**: `netem loss 100%` on both pairs for 10 s; 5 s in, each server prints a marker that cannot reach the client; then the profile is restored, and the time from the restore until the marker is on the client's screen is measured; 16 runs.

Each table row gives median / p90 for each implementation.
The verdict uses a 95% bootstrap interval (2000 resamples, fixed seed) of the difference of the medians, mosh-rs minus mosh 1.4.0; lower is better everywhere.
"same" means the interval contains zero, or the difference is below a floor nobody could notice: 1 ms for keystrokes, 20 ms (one frame) for setup, burst and blackout times, 1 ms of CPU per burst, 0.1% of a CPU in the stream, 1000 bytes per burst and 100 B/s in the stream.
The verdict is computed by the harness, not chosen afterwards.

### Reproduce

```sh
cargo build --release -p mosh -p mosh-tools
tools/bench/netem.sh docs/benchmarks/netem-YYYY-MM-DD           # all profiles and metrics, about 70 minutes
tools/bench/netem.sh OUTDIR --profiles rtt200 --only keystroke  # one cell
```

`netem.sh` asks for sudo, builds the namespaces, runs `target/release/bench --netem`, writes `table.txt`, `raw.log` and `run.txt` into the output directory, and removes the namespaces and sshd on exit, also on errors and Ctrl-C.

### Checking the harness (A/A)

Before trusting a difference, the same harness was run with mosh 1.4.0 in both columns (`--rust-dir` pointing at links to the `/usr/bin` binaries), on clean and rtt300-loss15, right after the main run and under similar load ([netem-aa-2026-12-08/table.txt](benchmarks/netem-aa-2026-12-08/table.txt)).
All 26 rows came out "same", so the two veth pairs, the alternation and the verdict rule do not favour either column.
The A/A run also shows how large pure noise is: the medians of identical binaries differed by up to 32 ms for setup on clean, 18 ms for the burst on clean, and 350 ms for blackout recovery.

This check found one harness bug before the run: without a random idle time before each blackout, every run had the same length, each session met the restore at the same point of its heartbeat cycle every time, and the two identical columns differed by a constant 60 ms.
The blackout metric now idles a random 0-3 s first.

## Results

The tables are generated from [netem-2026-12-08/table.txt](benchmarks/netem-2026-12-08/table.txt) without editing.
"samples" is the number of samples of mosh-rs + mosh 1.4.0; "diff" is mosh-rs minus mosh 1.4.0, in the row's unit.

### Session setup

Most of this is ssh (TCP and key exchange round trips); the launcher's own cost is the constant part.

#### setup: mosh launcher to first frame

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 429.6 / 432.4 ms | 495.6 / 500.1 ms | 10+10 | mosh-rs better (diff -66.0, 95% CI -68.4..-44.0) |
| rtt50 | 1072 / 1074 ms | 1138 / 1149 ms | 10+10 | mosh-rs better (diff -65.9, 95% CI -73.3..-28.3) |
| rtt200 | 3022 / 3024 ms | 3088 / 3102 ms | 10+10 | mosh-rs better (diff -65.5, 95% CI -70.5..-63.6) |
| rtt200-jitter | 3028 / 3111 ms | 3097 / 3147 ms | 10+10 | same (diff -68.5, 95% CI -113.9..+1.74) |
| rtt100-loss5 | 1984 / 2547 ms | 2382 / 4081 ms | 10+10 | same (diff -398.7, 95% CI -877.6..+88.9) |
| rtt300-loss15 | 8973 / 12313 ms | 7774 / 13564 ms | 10+10 | same (diff +1198, 95% CI -5989..+3043) |
| rate1mbit | 1148 / 1151 ms | 1213 / 1231 ms | 10+10 | same (diff -65.3, 95% CI -148.6..+27.8) |

### Keystroke to screen

With `adaptive`, predictions are shown once mosh's send interval (about half the smoothed RTT) passes 30 ms, which happens from rtt50 up; on clean, both show the server's echo (about 9.5 ms, mostly mosh's deliberate send delays).

#### keystroke, predict=adaptive

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 9.49 / 9.54 ms | 9.69 / 9.76 ms | 100+100 | same (diff -0.21, 95% CI -0.22..-0.19) |
| rtt50 | 0.09 / 0.19 ms | 0.09 / 0.11 ms | 100+100 | same (diff -0.00, 95% CI -0.00..+0.01) |
| rtt200 | 0.09 / 0.11 ms | 0.09 / 0.10 ms | 100+100 | same (diff -0.00, 95% CI -0.01..+0.00) |
| rtt200-jitter | 0.08 / 0.11 ms | 0.09 / 0.10 ms | 100+100 | same (diff -0.00, 95% CI -0.01..+0.00) |
| rtt100-loss5 | 0.10 / 1.06 ms | 0.12 / 1.28 ms | 100+100 | same (diff -0.02, 95% CI -0.06..+0.01) |
| rtt300-loss15 | 0.10 / 0.58 ms | 0.10 / 0.39 ms | 100+100 | same (diff -0.00, 95% CI -0.01..+0.01) |
| rate1mbit | 0.10 / 0.30 ms | 0.10 / 0.31 ms | 100+100 | same (diff +0.00, 95% CI -0.01..+0.01) |

#### keystroke, predict=never

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 9.47 / 9.52 ms | 9.68 / 9.75 ms | 100+100 | same (diff -0.21, 95% CI -0.22..-0.19) |
| rtt50 | 59.6 / 59.6 ms | 59.8 / 59.9 ms | 100+100 | same (diff -0.22, 95% CI -0.24..-0.20) |
| rtt200 | 209.6 / 209.6 ms | 209.8 / 209.8 ms | 100+100 | same (diff -0.21, 95% CI -0.24..-0.20) |
| rtt200-jitter | 210.4 / 222.2 ms | 209.6 / 221.7 ms | 100+100 | same (diff +0.77, 95% CI -1.63..+4.20) |
| rtt100-loss5 | 109.6 / 117.5 ms | 109.8 / 136.8 ms | 100+100 | same (diff -0.22, 95% CI -0.41..-0.02) |
| rtt300-loss15 | 309.7 / 460.9 ms | 310.1 / 612.8 ms | 100+100 | same (diff -0.34, 95% CI -0.87..+0.21) |
| rate1mbit | 61.5 / 63.2 ms | 61.8 / 63.1 ms | 100+100 | same (diff -0.23, 95% CI -0.31..-0.15) |

### Burst: 100000 lines of seq

The time is set by the frame timing both share, and mosh sends only the screens it has time for, so the bytes are small (a few frames) and depend on timing more than on the output size.

#### burst: 100000 lines until on screen

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 149.4 / 150.1 ms | 149.9 / 150.5 ms | 10+10 | same (diff -0.49, 95% CI -1.28..+0.52) |
| rtt50 | 209.1 / 209.9 ms | 210.0 / 215.8 ms | 10+10 | same (diff -0.89, 95% CI -30.8..+0.20) |
| rtt200 | 411.6 / 412.0 ms | 412.2 / 413.8 ms | 10+10 | same (diff -0.62, 95% CI -2.17..+0.55) |
| rtt200-jitter | 410.9 / 420.4 ms | 406.6 / 418.5 ms | 10+10 | same (diff +4.29, 95% CI -88.6..+11.1) |
| rtt100-loss5 | 213.1 / 265.1 ms | 263.0 / 267.1 ms | 10+10 | same (diff -49.9, 95% CI -51.5..+47.9) |
| rtt300-loss15 | 460.9 / 883.1 ms | 461.8 / 758.9 ms | 10+10 | same (diff -0.89, 95% CI -92.9..+412.2) |
| rate1mbit | 171.8 / 198.8 ms | 197.9 / 211.0 ms | 10+10 | same (diff -26.1, 95% CI -34.9..+19.6) |

#### burst: client CPU

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 1.25 / 1.37 ms | 1.55 / 1.66 ms | 10+10 | same (diff -0.30, 95% CI -0.43..-0.18) |
| rtt50 | 1.33 / 1.46 ms | 1.57 / 1.90 ms | 10+10 | same (diff -0.25, 95% CI -0.54..-0.12) |
| rtt200 | 0.86 / 1.05 ms | 1.32 / 1.42 ms | 10+10 | same (diff -0.45, 95% CI -0.53..-0.27) |
| rtt200-jitter | 0.86 / 0.98 ms | 1.29 / 1.42 ms | 10+10 | same (diff -0.42, 95% CI -0.52..-0.20) |
| rtt100-loss5 | 0.92 / 1.14 ms | 1.34 / 1.53 ms | 10+10 | same (diff -0.41, 95% CI -0.58..-0.28) |
| rtt300-loss15 | 0.72 / 0.81 ms | 1.12 / 1.24 ms | 10+10 | same (diff -0.40, 95% CI -0.54..-0.26) |
| rate1mbit | 1.18 / 1.29 ms | 1.68 / 1.82 ms | 10+10 | same (diff -0.50, 95% CI -0.63..-0.37) |

#### burst: server CPU

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 135.8 / 143.7 ms | 137.8 / 141.8 ms | 10+10 | same (diff -2.04, 95% CI -11.3..+5.75) |
| rtt50 | 130.1 / 138.6 ms | 137.1 / 140.0 ms | 10+10 | mosh-rs better (diff -6.99, 95% CI -29.2..-1.85) |
| rtt200 | 121.0 / 133.8 ms | 117.6 / 128.2 ms | 10+10 | same (diff +3.39, 95% CI -7.59..+14.4) |
| rtt200-jitter | 85.4 / 91.4 ms | 106.0 / 108.6 ms | 10+10 | mosh-rs better (diff -20.6, 95% CI -22.2..-18.6) |
| rtt100-loss5 | 83.4 / 84.9 ms | 107.2 / 114.8 ms | 10+10 | mosh-rs better (diff -23.8, 95% CI -29.9..-21.0) |
| rtt300-loss15 | 106.7 / 124.5 ms | 110.1 / 127.3 ms | 10+10 | same (diff -3.36, 95% CI -30.7..+16.6) |
| rate1mbit | 84.7 / 111.0 ms | 106.4 / 108.3 ms | 10+10 | mosh-rs better (diff -21.7, 95% CI -23.9..-4.46) |

#### burst: bytes server to client

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 2090 / 2216 B | 2043 / 2184 B | 10+10 | same (diff +47.0, 95% CI -96.0..+156.0) |
| rtt50 | 1753 / 1929 B | 1742 / 1876 B | 10+10 | same (diff +11.0, 95% CI -264.0..+290.0) |
| rtt200 | 681.0 / 720.0 B | 693.0 / 795.0 B | 10+10 | same (diff -12.0, 95% CI -78.0..+46.0) |
| rtt200-jitter | 662.0 / 702.0 B | 685.0 / 776.0 B | 10+10 | same (diff -23.0, 95% CI -191.0..+28.0) |
| rtt100-loss5 | 727.0 / 986.0 B | 911.0 / 995.0 B | 10+10 | same (diff -184.0, 95% CI -239.0..+150.0) |
| rtt300-loss15 | 427.0 / 572.0 B | 518.0 / 685.0 B | 10+10 | same (diff -91.0, 95% CI -359.0..+40.0) |
| rate1mbit | 1215 / 1529 B | 1327 / 1530 B | 10+10 | same (diff -112.0, 95% CI -322.0..+211.0) |

#### burst: bytes client to server

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 339.0 / 351.0 B | 342.0 / 387.0 B | 10+10 | same (diff -3.00, 95% CI -37.0..+13.0) |
| rtt50 | 575.0 / 585.0 B | 575.0 / 585.0 B | 10+10 | same (diff +0.00, 95% CI -13.0..+9.00) |
| rtt200 | 674.0 / 688.0 B | 672.0 / 732.0 B | 10+10 | same (diff +2.00, 95% CI -58.0..+115.0) |
| rtt200-jitter | 572.0 / 588.0 B | 458.0 / 578.0 B | 10+10 | same (diff +114.0, 95% CI -5.00..+129.0) |
| rtt100-loss5 | 569.0 / 584.0 B | 559.0 / 576.0 B | 10+10 | same (diff +10.0, 95% CI -5.00..+138.0) |
| rtt300-loss15 | 561.0 / 590.0 B | 462.0 / 587.0 B | 10+10 | same (diff +99.0, 95% CI -91.0..+230.0) |
| rate1mbit | 568.0 / 578.0 B | 560.0 / 575.0 B | 10+10 | same (diff +8.00, 95% CI -74.0..+16.0) |

### Stream: a line every 10 ms for 60 s

CPU is in percent of one core, bytes in bytes per second (whole frames on the veth).

#### stream: client CPU

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 0.53 / 0.54 % | 0.63 / 0.66 % | 6+6 | same (diff -0.10, 95% CI -0.18..-0.03) |
| rtt50 | 0.45 / 0.48 % | 0.58 / 0.60 % | 6+6 | mosh-rs better (diff -0.13, 95% CI -0.15..-0.09) |
| rtt200 | 0.20 / 0.21 % | 0.27 / 0.28 % | 6+6 | same (diff -0.06, 95% CI -0.08..-0.04) |
| rtt200-jitter | 0.20 / 0.20 % | 0.25 / 0.27 % | 6+6 | same (diff -0.06, 95% CI -0.07..-0.05) |
| rtt100-loss5 | 0.30 / 0.31 % | 0.38 / 0.39 % | 6+6 | same (diff -0.08, 95% CI -0.09..-0.06) |
| rtt300-loss15 | 0.14 / 0.15 % | 0.18 / 0.21 % | 6+6 | same (diff -0.05, 95% CI -0.07..-0.03) |
| rate1mbit | 0.49 / 0.50 % | 0.60 / 0.61 % | 6+6 | mosh-rs better (diff -0.11, 95% CI -0.12..-0.10) |

#### stream: server CPU

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 0.90 / 0.93 % | 1.28 / 1.30 % | 6+6 | mosh-rs better (diff -0.38, 95% CI -0.47..-0.26) |
| rtt50 | 0.72 / 0.82 % | 1.03 / 1.08 % | 6+6 | mosh-rs better (diff -0.31, 95% CI -0.36..-0.22) |
| rtt200 | 0.53 / 0.55 % | 0.59 / 0.61 % | 6+6 | same (diff -0.06, 95% CI -0.10..-0.03) |
| rtt200-jitter | 0.56 / 0.58 % | 0.63 / 0.66 % | 6+6 | same (diff -0.08, 95% CI -0.11..-0.06) |
| rtt100-loss5 | 0.65 / 0.67 % | 0.80 / 0.83 % | 6+6 | mosh-rs better (diff -0.15, 95% CI -0.18..-0.12) |
| rtt300-loss15 | 0.41 / 0.44 % | 0.45 / 0.47 % | 6+6 | same (diff -0.04, 95% CI -0.06..-0.00) |
| rate1mbit | 0.87 / 0.92 % | 1.15 / 1.20 % | 6+6 | mosh-rs better (diff -0.28, 95% CI -0.31..-0.24) |

#### stream: server to client

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 10946 / 10963 B/s | 10399 / 10417 B/s | 6+6 | mosh-rs WORSE (diff +547.3, 95% CI +378.2..+640.7) |
| rtt50 | 8597 / 8673 B/s | 8174 / 8245 B/s | 6+6 | mosh-rs WORSE (diff +423.4, 95% CI +196.2..+580.7) |
| rtt200 | 2876 / 2899 B/s | 2797 / 2840 B/s | 6+6 | same (diff +78.1, 95% CI -69.1..+210.6) |
| rtt200-jitter | 2884 / 2916 B/s | 2804 / 2861 B/s | 6+6 | same (diff +80.9, 95% CI -60.4..+187.5) |
| rtt100-loss5 | 5251 / 5314 B/s | 4967 / 5144 B/s | 6+6 | mosh-rs WORSE (diff +284.3, 95% CI +65.5..+539.0) |
| rtt300-loss15 | 2133 / 2342 B/s | 2186 / 2309 B/s | 6+6 | same (diff -52.6, 95% CI -176.0..+130.3) |
| rate1mbit | 8304 / 8331 B/s | 7925 / 7964 B/s | 6+6 | mosh-rs WORSE (diff +379.5, 95% CI +213.8..+504.7) |

#### stream: client to server

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 1097 / 1122 B/s | 1084 / 1109 B/s | 6+6 | same (diff +12.8, 95% CI -27.6..+48.0) |
| rtt50 | 1089 / 1111 B/s | 1094 / 1107 B/s | 6+6 | same (diff -5.46, 95% CI -17.9..+23.2) |
| rtt200 | 1076 / 1107 B/s | 1069 / 1113 B/s | 6+6 | same (diff +6.86, 95% CI -41.1..+70.3) |
| rtt200-jitter | 698.6 / 730.9 B/s | 696.2 / 712.4 B/s | 6+6 | same (diff +2.44, 95% CI -14.9..+29.4) |
| rtt100-loss5 | 903.7 / 962.4 B/s | 922.4 / 992.6 B/s | 6+6 | same (diff -18.7, 95% CI -99.1..+43.3) |
| rtt300-loss15 | 494.8 / 542.1 B/s | 538.0 / 561.4 B/s | 6+6 | same (diff -43.2, 95% CI -108.8..+27.3) |
| rate1mbit | 1052 / 1060 B/s | 1050 / 1068 B/s | 6+6 | same (diff +1.61, 95% CI -13.0..+12.2) |

### Recovery after a 10 s blackout

#### blackout 10 s: restore to screen

| profile | mosh-rs median / p90 | mosh 1.4.0 median / p90 | samples (rs+C++) | verdict |
| --- | --- | --- | --- | --- |
| clean | 750.5 / 1698 ms | 980.7 / 1442 ms | 16+16 | same (diff -230.2, 95% CI -854.8..+267.4) |
| rtt50 | 804.6 / 1615 ms | 522.1 / 1770 ms | 16+16 | same (diff +282.4, 95% CI -365.2..+600.9) |
| rtt200 | 852.0 / 1987 ms | 923.3 / 2058 ms | 16+16 | same (diff -71.3, 95% CI -955.6..+839.5) |
| rtt200-jitter | 1051 / 1980 ms | 839.0 / 1704 ms | 16+16 | same (diff +212.1, 95% CI -209.6..+927.5) |
| rtt100-loss5 | 998.2 / 1724 ms | 765.4 / 2036 ms | 16+16 | same (diff +232.7, 95% CI -431.0..+795.3) |
| rtt300-loss15 | 816.4 / 2132 ms | 1378 / 2479 ms | 16+16 | same (diff -561.9, 95% CI -873.0..+305.1) |
| rate1mbit | 683.3 / 1701 ms | 1023 / 1939 ms | 16+16 | same (diff -340.1, 95% CI -800.4..+324.9) |

### mosh-client startup on loopback

From the loopback harness (`target/release/bench --only startup`, 20 runs each, [loopback-startup-2026-12-08.txt](benchmarks/loopback-startup-2026-12-08.txt)), taken right after the netem runs with the load average at 7.7:

| metric | mosh-rs | mosh 1.4.0 |
| --- | --- | --- |
| client start to its first terminal write, median / p90 | 1.44 / 1.84 ms | 3.00 / 3.82 ms |
| client start to the first frame, median / p90 | 252.3 / 252.8 ms | 257.0 / 257.7 ms |

The first frame takes about 250 ms in both because the server's first send interval is its 250 ms maximum (upstream's RTT estimate starts at 1 s).


## Where mosh-rs is worse or no better

- **Bytes from server to client when the screen scrolls continuously: mosh-rs v0.1.4 sends 4-5% more, later versions 3-4%, as much as C++ mosh master** (v0.1.4 in this run, stream: +547 B/s on clean, +423 B/s at rtt50, +284 B/s at rtt100-loss5, +380 B/s at rate1mbit; the other profiles are "same" within noise).
  Both send exactly the same number of packets (2994 server packets in 60 s on clean, one frame every 20 ms), but mosh-rs packets are on average 10.5 bytes larger (218.7 against 208.2 bytes per frame on clean, from the packet counters in `raw.log`).
  Most of the cause is upstream, not the port: mosh master added OSC 8 hyperlink support after 1.4.0 (commits 0618218 and decd9b7), and its `Display::new_frame` calls `update_hyperlink( Hyperlink(), true )` whenever a frame scrolls, which writes `ESC ] 8 ; ; ESC \` (7 bytes, little to compress in a 200-byte frame) into the frame.
  mosh-rs ports that code (`crates/terminal/src/terminaldisplay.rs`, the `update_hyperlink(&Hyperlink::default(), true)` call in the scroll path) as CLAUDE.md requires, and mosh 1.4.0 has no hyperlink code at all.
  To check this, the stream was run again with C++ mosh master (decd9b7, built in `upstream/`) in the mosh-rs column ([netem-master-stream-2026-12-08/table.txt](benchmarks/netem-master-stream-2026-12-08/table.txt)): master also sends more than 1.4.0 (+387 B/s on clean, +321 B/s at rate1mbit), with the same packet count and 7.7 bytes more per packet.
  So about 7.7 of mosh-rs's 10.5 extra bytes per packet are upstream master's behavior.
  The remaining 2-3 bytes per packet (about 1.3% of the stream) were mosh-rs's own: its compressor, not the screen diff or the protobuf encoding.
  To find them, both servers ran the same stream (3000 lines, 10 ms apart, on loopback) and logged every Instruction they compressed, with the compressed size (the C++ server through an `LD_PRELOAD` wrapper around zlib's `compress()`, mosh-rs through temporary logging in `compress_str`).
  Decoded, the 1533 Instructions of each server had the same fields in the same order and the same sizes within the noise of the timestamps in the text (mean 163.0 bytes C++, 162.9 mosh-rs; diff 137.6 and 137.4; chaff 7.99 and 7.92), but compressed they were 134.13 bytes (C++) against 136.79 (mosh-rs).
  Python's zlib (system zlib 1.3) compressed mosh-rs's own Instructions to 134.05 bytes, and returned exactly the size the C++ server logged for all 1533 of its Instructions, but a different size than mosh-rs for 1449 of 1533.
  The cause is zlib-rs (0.6.8, flate2's `zlib-rs` backend), which at the default level 6 runs zlib-ng's `deflate_medium` algorithm, where zlib runs `deflate_slow` (lazy matching); its output is valid but 2.7 bytes larger on these 160-byte frames.
  On the same inputs miniz_oxide gave 146.8 bytes and flate2's C `zlib` backend 134.05, byte-identical to system zlib.
  mosh-rs now builds the C zlib from the source bundled with libz-sys (zlib 1.4, byte-identical to system zlib 1.3 on all 1533 frames and on 542 further inputs of up to 1 MB) and links it statically on every target, and `tests/tests/transport_roundtrip.rs` (`compressor_output_matches_upstream`) checks two frames against the bytes the C++ server produced.
  The stream run again with that build ([netem-zlib-stream-2026-12-08/table.txt](benchmarks/netem-zlib-stream-2026-12-08/table.txt), clean and rate1mbit only, load average 15-20 from other jobs): mosh-rs is 8.2 bytes per packet above 1.4.0 on clean (215.0 against 206.8) and 7.2 at rate1mbit (221.7 against 214.5), where C++ master was 7.7 and 7.6, so what is left is master's OSC 8 sequence.
  In bytes per second that is +373 B/s on clean (3.7%) and +252 B/s at rate1mbit (3.2%), against +387 and +321 for C++ master.
  The same bytes are likely why the burst rows show mosh-rs a few dozen bytes higher on clean and rtt50, within noise.
  At 1 Mbit/s this costs nothing visible (the burst and keystroke rows are the same), but on a metered link mosh-rs v0.1.4 uses about 5% more downstream data for scrolling output, and later versions about 3.5% more, as much as C++ mosh master.
- **Keystroke latency is the same**, with and without prediction.
  Without prediction mosh-rs is 0.2 ms faster in six of the seven profiles (for example 209.6 ms against 209.8 ms at 200 ms RTT; at rtt200-jitter it is 0.8 ms slower, within noise); that difference is real where the interval excludes zero, but far below the 1 ms floor.
- **Burst completion time is the same** in every profile.
  The time is set by mosh's frame timing (frames at least 20 ms apart, the send interval growing with the RTT), which both implementations share.
- **Recovery after a blackout is the same**, and very noisy in both (p90 up to 2.5 s).
  After 10 s without hearing from the peer (`ACTIVE_RETRY_TIMEOUT`), a sender stops resending at frame rate and only sends with its heartbeat every 3 s (`ACK_INTERVAL`), so the recovery is set by where the restore falls between heartbeats.
  This is upstream's design, shared by both.
- **Session setup over lossy links is the same**: under loss, ssh's TCP retransmissions dominate (medians of 9.0 s and 7.8 s at rtt300-loss15, with p90s of 12.3 s and 13.6 s), and the 66 ms the launcher saves disappears in that noise.
- **Burst server CPU is the same** on clean, rtt200 and rtt300-loss15, and mosh-rs is better on the other profiles.

## Raw data

- [netem-2026-12-08/](benchmarks/netem-2026-12-08/): the run above (`table.txt`, `raw.log` with every sample, `run.txt`).
- [netem-aa-2026-12-08/](benchmarks/netem-aa-2026-12-08/): the A/A check.
- [netem-master-stream-2026-12-08/](benchmarks/netem-master-stream-2026-12-08/): the stream with C++ mosh master in the mosh-rs column, for the bytes explanation.
- [netem-zlib-stream-2026-12-08/](benchmarks/netem-zlib-stream-2026-12-08/): the stream (clean and rate1mbit) with mosh-rs built with the C zlib, after the bytes explanation.
- [loopback-startup-2026-12-08.txt](benchmarks/loopback-startup-2026-12-08.txt): mosh-client's own startup cost on loopback (`bench --only startup`).

Each `raw.log` line starting with `raw ` is one sample, as `key=value` fields: `raw keystroke profile=rtt200 predict=never impl=mosh-rs key=17 ms=209.553`.
