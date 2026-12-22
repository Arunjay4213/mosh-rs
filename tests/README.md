# Tests

`tests/run-all.sh` runs everything: each cargo integration test, `lib-bin-doc` (the workspace's lib, bin and doc tests), and every executable `tests/*.sh` driver.
The cargo tests run one after another; `scrollback.sh` runs after them (it SIGKILLs anything bound in its ports 61500-61599, a range no cargo test uses); every other driver runs alongside them.
Each item prints one block (its tail when it passed, all of it when it failed, full logs in `target/run-all/`), then a PASS/FAIL line per item and the wall time.
It exports `MOSH_CI_FULL=1` unless that is already 0.

To run a subset, for example in a CI shard, name the items, comma-separated, globs allowed:

```sh
RUN_ALL_ONLY=client_e2e,transport-impaired.sh tests/run-all.sh
RUN_ALL_ONLY='lib-bin-doc,*_conformance' tests/run-all.sh
```

A pattern that matches nothing exits 2 and lists every name, so a typo cannot silently skip tests.
A set of shards must together cover every name, including `lib-bin-doc`.
The interop matrix and upstream's test suite are described in `tests/interop/README.md`.

## Splitting the long scrollback tests across CI shards

Both scrollback tests can run as any subset, alone or side by side with other tests.
Every subset proves the same things it proves in a full run.

### `tests/scrollback.sh` (the scrollback oracle, PLAN.md section 3 oracle 6; about 270 s in all)

```sh
tests/scrollback.sh --list                       # the variant names, one per line
tests/scrollback.sh                              # all variants (what run-all.sh does)
tests/scrollback.sh clean vim                    # the named variants
SCROLLBACK_VARIANTS=clean,vim tests/scrollback.sh  # the same, from the environment
```

Arguments win over `SCROLLBACK_VARIANTS`; names are separated by commas or spaces.
Each variant starts and ends its own sessions and its own tmux server, so any subset runs alone.
Sessions on one machine take `/tmp/mosh-rs-interop.lock` and use UDP ports 61500-61599, so concurrent runs on one machine wait for each other.
On separate runners they run in parallel.
Measured alone on an 8-core arm64 Linux VM: loss30 173 s, dropped 23 s, clean 10 s, altscreen 5 s, resize 5 s, every other variant 3 s or less.
A failing variant prints its reason, the checker's counts, any screen diff and the screen at the failure to stdout.
Needs tmux 3.2 or later, vim, less, ss, python3, flock and passwordless `ssh localhost`; a missing one is reported as a FAIL with its name.

Shards that split it evenly:

```sh
SCROLLBACK_VARIANTS=loss30 tests/scrollback.sh
SCROLLBACK_VARIANTS=clean,vim,clear,altscreen,resize,shrink,grow,oldserver,dropped,startloss tests/scrollback.sh
```

### `tests/tests/attach.rs`

```sh
cargo test --release -p mosh-tests --test attach
```

Sessions moved between stock and mosh-rs clients (PLAN.md 13.1), over `ssh localhost`, on UDP ports 62000-62099; about 20 s.
Also every way to leave a session (window closed, detach key, signals, no network) with stock and mosh-rs servers.
Every test has its own socket directory, so they run in parallel and next to real sessions.

### `tests/install-server.sh`

First connects to hosts without a `mosh-server` (PLAN.md 13.4), and listing, attaching to and ending sessions there, in Docker containers.
What it needs is at the top of the file; CI does not run it.

### `tests/tests/relay.rs`

```sh
cargo test --release -p mosh-tests --test relay
```

Sessions on a network that blocks UDP (PLAN.md 13.2), over `ssh 127.0.0.1`, with `udp-impair` as the network, on UDP ports 62110-62119.
Also leaving such a session and coming back to it.

### `tests/tests/terminal_extensions_e2e.rs`

```sh
cargo test --release -p mosh-tests --test terminal_extensions_e2e
```

Notifications, keyboard modes, text styles and colour queries (PLAN.md 13.3), with stock and mosh-rs peers.

### `tests/tests/scrollback_server.rs` (13 tests)

```sh
cargo test --release -p mosh-tests --test scrollback_server -- --list
cargo test --release -p mosh-tests --test scrollback_server -- --exact live::rust_server_loss30_delay100
cargo test --release -p mosh-tests --test scrollback_server -- --skip live::
cargo test --release -p mosh-tests --test scrollback_server -- live::
```

Every test runs alone with `--exact <name>` and in parallel with the others (`--test-threads=N`).
The four `live::` tests hold `/tmp/mosh-rs-interop.lock` for their sessions, so they run one at a time on one machine.
Measured alone on the same VM: `live::rust_server_loss30_delay100` 24 s (`seq 1 10000` through 30% loss; the full 50,000 lines through the same loss are `tests/scrollback.sh loss30`), `live::rust_server_blackout_10s` 21 s, `live::rust_server_clean` 9 s, every other test 2 s or less.
All 13 with `--test-threads=13`: 55 s.
