# How mosh-rs is tested

The checks compare mosh-rs with upstream's own C++ code.
The commands are in `tests/` and the results in [STATUS.md](../STATUS.md).

- Reference oracles: small C++ harnesses linked against the upstream build dump the emulator's screen, `new_frame` output, and encrypted packets, and the Rust versions must produce byte-identical output.
- Crypto: every packet is encrypted with AES-128-OCB3 from the RustCrypto [`aes`](https://crates.io/crates/aes) and [`ocb3`](https://crates.io/crates/ocb3) crates, and the key schedule is wiped on drop as in upstream.
  `tests/tests/crypto_conformance.rs` encrypts and decrypts random packets with both implementations; the output is byte-identical, both reject tampered packets and malformed keys, and the RFC 7253 test vectors pass.
- Differential fuzzing runs generated escape-sequence inputs and random screen pairs through both emulators, and any mismatch is minimized and fixed.
- Recorded sessions (bash, vim, less, htop, tmux, the Claude Code TUI, `seq`, a resize, 256-color and truecolor, wide characters and emoji) and inputs from upstream's own emulation tests are replayed through both emulators.
- The interop matrix and upstream's `make check` run with mosh-rs and C++ programs in every combination (see [Compatibility](#compatibility)).
- End-to-end tests drive the real binaries, mostly in tmux, and most cases also run the C++ program for comparison.
  They cover the client, the server, prediction timing at 300 ms round trip, the launcher's options and messages compared with `/usr/bin/mosh`, terminfo answers for every terminal type, and a hostile scrollback server.
- The scrollback oracle requires `seq 1 50000` run through mosh-rs inside tmux to appear in history exactly, with no gaps, duplicates, or blank lines.
  That includes runs under 30% loss, around vim, less and `clear`, across a width resize, and against an upstream server (height resizes have the known limit in [Scrollback](USAGE.md#scrollback)).

The main recorded results, from v0.1.2: the interop matrix passed, differential fuzzing found no mismatches, recorded sessions were cell-exact at two sizes, terminfo answers were identical, and `make check` failed only where upstream expects it.

The terminal, network, and mosh crates use `#![forbid(unsafe_code)]`.
`unsafe` appears only in the platform crate, and each block has a stated invariant.
In a test with a v0.1 version, a hostile server that sends a 1,000,000-line-feed history line was rejected while the client peaked at 6.2 MB of memory.

The transport is a line-by-line port of upstream's, apart from the differences that [PLAN.md](../PLAN.md) sections 9 and 13 list.

## Compatibility

Each cell is the interop test ([PLAN.md](../PLAN.md) section 3, oracle 4) run once per screen scenario.
A run is a scripted session over loopback through the `udp-impair` proxy, and its final screen is compared against a direct run of the same script.
The mosh 1.4 binaries are the Ubuntu 24.04 package.

| Client / server | Clean | 5% loss | 30% loss, 200 ms, reorder | 2 min blackout | Client roams |
| --- | :---: | :---: | :---: | :---: | :---: |
| mosh-rs client / mosh-rs server | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh-rs client / mosh 1.4 server | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh 1.4 client / mosh-rs server | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh 1.4 client / mosh 1.4 server (baseline) | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh-rs client with `--scrollback` / mosh-rs server | ✅ | ✅ | ✅ | ✅ | ✅ |
| mosh-rs client with `--scrollback` / mosh 1.4 server | ✅ | ✅ | ✅ | ✅ | ✅ |

✅ verified by the interop test (`INTEROP_FULL=1 tests/interop.sh`), with the screen scenarios seq, colors, vim, wide characters, resize and typing, on an 8-core arm64 Linux VM at commit 728e468, shortly before v0.1.0 (results in [STATUS.md](../STATUS.md)).
These runs cover screen synchronization, not the features added in 0.2.0.
In the loss columns, loss starts once the session is up; session setup with 30% loss from the first packet is checked separately by `tests/interop-setup-loss.sh`.
Upstream's own test suite (`make check`, from the decd9b7 tree) also passes with a mosh-rs server, a mosh-rs client and both, with the same expected failures as upstream.

## Loopback measurements before v0.1.0

The targets come from [PLAN.md](../PLAN.md) section 5.
These numbers are from commit 7cab26f, shortly before v0.1.0.
`tools/bench` compared it with C++ mosh 1.4.0 (Ubuntu 24.04 package) on the same machine, an 8-core arm64 Linux VM (Neoverse-V1), with `target/release/bench --hour`.
[tools/bench/README.md](../tools/bench/README.md) describes the workload.

| Metric | Target | mosh-rs | mosh 1.4.0 |
| --- | --- | --- | --- |
| Idle CPU over 60 s, client and server | 0.0% | 0.00%, 0.00% | 0.00%, 0.00% |
| Resident memory after a 1 hour session, client | no more than mosh 1.4.0 | 4.1 MiB | 14.3 MiB |
| Resident memory after a 1 hour session, server | no more than mosh 1.4.0 | 2.5 MiB | 9.9 MiB |
| Static binary size (aarch64 musl): mosh, mosh-client, mosh-server | under 4 MB | 0.8 MB, 1.2 MB, 1.1 MB | not measured (Perl script and dynamically linked binaries) |
| Client startup to its first terminal write | under 20 ms | 1.40 ms | 2.94 ms |
| Startup to the first frame, loopback | no slower than mosh 1.4.0 | 252.2 ms | 256.6 ms |
| Keystroke to screen with prediction, 300 ms RTT | one render, no visible delay | 0.09 ms, one render | 0.08 ms, one render |
| `seq 1 100000` until done on screen, loopback | no slower than mosh 1.4.0 | 110 ms | 130 ms |

Notes:

- The first frame takes about 250 ms in both because upstream's round-trip estimate starts at 1 second, which sets the first send interval to its 250 ms maximum; the measured commit keeps upstream's timing, which 0.2.0 changes ([PLAN.md](../PLAN.md) section 13.5).
- Part of the memory difference is shared-library pages: the static mosh-rs binaries load no shared libraries.
- Where several runs were taken, the number is the median.

[docs/BENCHMARKS.md](BENCHMARKS.md) compares v0.1.4 with mosh 1.4.0 over networks shaped by the kernel (tc netem: 50-300 ms round trips, jitter, 5% and 15% loss, 1 Mbit/s), with the method, every table and the raw data.
In short: keystroke latency, burst and blackout recovery times were the same; mosh-rs used less CPU (mosh-server 19-30% less on streaming output up to 100 ms RTT) and its launcher saved about 66 ms per connection.
It sent 4-5% more bytes when the screen scrolls continuously, and 3-4% more after its compressor was replaced by the C zlib shortly before v0.1.5.
