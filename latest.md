result: failure
commit: cc656894cdba5b1c74e309060d664b20e2b239a3
branch: agent/fixes
pr: 69
subject: mosh-server writes utmp records through libutempter's helper; scrollback decision survives a lost start; README quick start
run: https://github.com/Arunjay4213/mosh-rs/actions/runs/48127910846
fmt: success
clippy: success
test: cancelled

## log-clippy: failures
```
```

## log-clippy (last 80 lines)
```
  Downloaded rand_core v0.10.1
  Downloaded ocb3 v0.2.0
  Downloaded aes v0.9.4
  Downloaded bitflags v2.13.2
  Downloaded dbl v0.5.0
  Downloaded aead v0.6.1
  Downloaded cfg-if v1.0.5
  Downloaded crypto-common v0.2.2
  Downloaded getrandom v0.4.3
  Downloaded inout v0.2.2
  Downloaded rand v0.10.4
  Downloaded bytes v1.12.1
  Downloaded syn v2.0.119
  Downloaded cipher v0.5.2
  Downloaded unicode-ident v1.0.27
  Downloaded prost-derive v0.14.6
  Downloaded proc-macro2 v1.0.107
  Downloaded cfg_aliases v0.2.2
  Downloaded cpubits v0.1.1
  Downloaded memoffset v0.9.1
  Downloaded nix v0.31.3
  Downloaded anyhow v1.0.104
  Downloaded itertools v0.14.0
  Downloaded quote v1.0.47
  Downloaded flate2 v1.1.11
  Downloaded cmov v0.5.4
  Downloaded cpufeatures v0.3.1
  Downloaded chacha20 v0.10.2
  Downloaded typenum v1.20.1
  Downloaded zlib-rs v0.6.8
  Downloaded prost v0.14.6
  Downloaded either v1.19.0
  Downloaded libc v0.2.191
  Downloaded zeroize v1.9.1
  Downloaded hybrid-array v0.4.15
  Downloaded ctutils v0.4.3
   Compiling libc v0.2.191
    Checking cfg-if v1.0.5
   Compiling getrandom v0.4.3
    Checking rand_core v0.10.1
   Compiling autocfg v1.5.1
   Compiling cfg_aliases v0.2.2
   Compiling nix v0.31.3
   Compiling memoffset v0.9.1
    Checking bitflags v2.13.2
    Checking cpufeatures v0.3.1
    Checking chacha20 v0.10.2
    Checking typenum v1.20.1
   Compiling proc-macro2 v1.0.107
   Compiling quote v1.0.47
   Compiling unicode-ident v1.0.27
   Compiling anyhow v1.0.104
   Compiling either v1.19.0
   Compiling itertools v0.14.0
    Checking hybrid-array v0.4.15
   Compiling syn v2.0.119
    Checking rand v0.10.4
    Checking crypto-common v0.2.2
    Checking inout v0.2.2
    Checking cmov v0.5.4
    Checking cipher v0.5.2
    Checking ctutils v0.4.3
    Checking aead v0.6.1
    Checking dbl v0.5.0
    Checking zlib-rs v0.6.8
    Checking cpubits v0.1.1
    Checking zeroize v1.9.1
    Checking bytes v1.12.1
    Checking aes v0.9.4
   Compiling prost-derive v0.14.6
    Checking ocb3 v0.2.0
    Checking mosh-terminal v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/terminal)
    Checking flate2 v1.1.11
    Checking mosh-platform v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/platform)
    Checking mosh-tools v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tools)
    Checking prost v0.14.6
    Checking mosh-network v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/network)
    Checking mosh v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/mosh)
    Checking mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 8.21s
```

## log-fmt: failures
```
```

## log-fmt (last 80 lines)
```
```

## log-test-client-ubuntu-24.04-arm: failures
```
```

## log-test-client-ubuntu-24.04-arm (last 80 lines)
```
  Downloaded syn v2.0.119
  Downloaded libc v0.2.191
   Compiling libc v0.2.191
   Compiling cfg-if v1.0.5
   Compiling getrandom v0.4.3
   Compiling rand_core v0.10.1
   Compiling autocfg v1.5.1
   Compiling cfg_aliases v0.2.2
   Compiling typenum v1.20.1
   Compiling memoffset v0.9.1
   Compiling hybrid-array v0.4.15
   Compiling nix v0.31.3
   Compiling proc-macro2 v1.0.107
   Compiling bitflags v2.13.2
   Compiling chacha20 v0.10.2
   Compiling quote v1.0.47
   Compiling unicode-ident v1.0.27
   Compiling inout v0.2.2
   Compiling anyhow v1.0.104
   Compiling either v1.19.0
   Compiling itertools v0.14.0
   Compiling cmov v0.5.4
   Compiling syn v2.0.119
   Compiling ctutils v0.4.3
   Compiling rand v0.10.4
   Compiling crypto-common v0.2.2
   Compiling cpufeatures v0.3.1
   Compiling dbl v0.5.0
   Compiling zeroize v1.9.1
   Compiling cpubits v0.1.1
   Compiling zlib-rs v0.6.8
   Compiling cipher v0.5.2
   Compiling aead v0.6.1
   Compiling bytes v1.12.1
   Compiling prost-derive v0.14.6
   Compiling ocb3 v0.2.0
   Compiling mosh-platform v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/platform)
   Compiling aes v0.9.4
   Compiling mosh-terminal v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/terminal)
   Compiling prost v0.14.6
   Compiling flate2 v1.1.11
   Compiling mosh-tools v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tools)
   Compiling mosh-network v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/network)
   Compiling mosh v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/mosh)
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 24.76s
== cargo test --release -p mosh-tests --test client_e2e
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.57s
     Running tests/client_e2e.rs (target/release/build/mosh-tests/b38b9f9996db36f7/out/client_e2e-b38b9f9996db36f7)

running 7 tests
    Finished `release` profile [optimized] target(s) in 0.02s
test escape_quit_restores_terminal ... ok
test escape_suspend_and_resume ... ok
test interactive_shell_and_resize ... ok
test command_output_and_exit ... ok
test killed_server_shows_last_contact ... ok
test no_server_times_out ... ok
test idle_cpu has been running for over 60 seconds
test idle_cpu ... ok

test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 61.66s

== cargo test --release -p mosh-tests --test prediction_e2e
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.16s
     Running tests/prediction_e2e.rs (target/release/build/mosh-tests/28c95aeb32c20549/out/prediction_e2e-28c95aeb32c20549)

running 3 tests
    Finished `release` profile [optimized] target(s) in 0.02s
test keystroke_shows_at_once_with_prediction ... ok
test unicode_input_with_prediction ... ok
test wrong_prediction_is_removed has been running for over 60 seconds
test wrong_prediction_is_removed ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 64.10s


shard client: all passed
```

## log-test-client-ubuntu-24.04: failures
```
```

## log-test-client-ubuntu-24.04 (last 80 lines)
```
  Downloaded nix v0.31.3
  Downloaded libc v0.2.191
   Compiling libc v0.2.191
   Compiling cfg-if v1.0.5
   Compiling getrandom v0.4.3
   Compiling rand_core v0.10.1
   Compiling autocfg v1.5.1
   Compiling cfg_aliases v0.2.2
   Compiling typenum v1.20.1
   Compiling memoffset v0.9.1
   Compiling hybrid-array v0.4.15
   Compiling nix v0.31.3
   Compiling cpufeatures v0.3.1
   Compiling proc-macro2 v1.0.107
   Compiling bitflags v2.13.2
   Compiling chacha20 v0.10.2
   Compiling unicode-ident v1.0.27
   Compiling quote v1.0.47
   Compiling inout v0.2.2
   Compiling anyhow v1.0.104
   Compiling either v1.19.0
   Compiling itertools v0.14.0
   Compiling cmov v0.5.4
   Compiling ctutils v0.4.3
   Compiling syn v2.0.119
   Compiling dbl v0.5.0
   Compiling zeroize v1.9.1
   Compiling cpubits v0.1.1
   Compiling zlib-rs v0.6.8
   Compiling rand v0.10.4
   Compiling crypto-common v0.2.2
   Compiling cipher v0.5.2
   Compiling prost-derive v0.14.6
   Compiling aead v0.6.1
   Compiling bytes v1.12.1
   Compiling flate2 v1.1.11
   Compiling mosh-platform v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/platform)
   Compiling ocb3 v0.2.0
   Compiling aes v0.9.4
   Compiling mosh-terminal v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/terminal)
   Compiling prost v0.14.6
   Compiling mosh-tools v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tools)
   Compiling mosh-network v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/network)
   Compiling mosh v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/mosh)
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 30.93s
== cargo test --release -p mosh-tests --test client_e2e
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.11s
     Running tests/client_e2e.rs (target/release/build/mosh-tests/66e0f78881d8f91d/out/client_e2e-66e0f78881d8f91d)

running 7 tests
    Finished `release` profile [optimized] target(s) in 0.02s
test escape_quit_restores_terminal ... ok
test escape_suspend_and_resume ... ok
test interactive_shell_and_resize ... ok
test command_output_and_exit ... ok
test killed_server_shows_last_contact ... ok
test no_server_times_out ... ok
test idle_cpu has been running for over 60 seconds
test idle_cpu ... ok

test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 61.96s

== cargo test --release -p mosh-tests --test prediction_e2e
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 5.82s
     Running tests/prediction_e2e.rs (target/release/build/mosh-tests/aadc02a027696041/out/prediction_e2e-aadc02a027696041)

running 3 tests
    Finished `release` profile [optimized] target(s) in 0.01s
test unicode_input_with_prediction ... ok
test wrong_prediction_is_removed ... ok
test keystroke_shows_at_once_with_prediction has been running for over 60 seconds
test keystroke_shows_at_once_with_prediction ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 63.25s


shard client: all passed
```

## log-test-conformance-ubuntu-24.04-arm: failures
```
```

## log-test-conformance-ubuntu-24.04-arm (last 80 lines)
```
Server now attached to client at 127.0.0.1:48838
Server now attached to client at 127.0.0.1:52913
test malformed_diffs_through_transport ... ok
test complete_roundtrip ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.09s

== cargo test --release -p mosh-tests --test transport_roundtrip
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 8.04s
     Running tests/transport_roundtrip.rs (target/release/build/mosh-tests/f6e2e46dc1a693e2/out/transport_roundtrip-f6e2e46dc1a693e2)

running 5 tests
test instruction_wire_format ... ok
Server now attached to client at 127.0.0.1:41648
test malformed_fragments_are_errors ... ok
test malformed_packets_through_transport ... ok
test fragment_round_trip ... ok
test compressor_round_trip ... ok

test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s

== cargo test --release -p mosh-tests --test transport_sync
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 5.70s
     Running tests/transport_sync.rs (target/release/build/mosh-tests/461349fc7995a876/out/transport_sync-461349fc7995a876)

running 1 test
Server now attached to client at 127.0.0.1:46451
test transport_sync ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.07s

== cargo test --release -p mosh-tests --test udp_impair
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.37s
     Running tests/udp_impair.rs (target/release/build/mosh-tests/fba7c6eebb607a41/out/udp_impair-fba7c6eebb607a41)

running 6 tests
    Finished `release` profile [optimized] target(s) in 0.01s
test blackout_silences_then_resumes ... ok
test loss_half_each_direction ... ok
test delay_applies_both_directions ... ok
test rebind_changes_source_port ... ok
test reorder_delivers_out_of_sequence ... ok
test stats_and_sigterm ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 16.10s

== cargo test --release -p mosh-tests --test platform_tty
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 5.69s
     Running tests/platform_tty.rs (target/release/build/mosh-tests/d86afed7b7d07295/out/platform_tty-d86afed7b7d07295)

running 1 test
test raw_mode_resize_and_large_write_through_a_pty ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s

== cargo test --release -p mosh-tests --test launcher
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.32s
     Running tests/launcher.rs (target/release/build/mosh-tests/a557e30d279cdb12/out/launcher-a557e30d279cdb12)

running 9 tests
test launches_session_on_dual_stack_name ... ok
    Finished `release` profile [optimized] target(s) in 0.02s
test missing_server_is_reported ... ok
test numeric_addresses_resolve_the_same_in_both_paths ... ok
test launches_session_with_user_at_ip_literal ... ok
test proxy_resolves_canonical_name_like_mosh_pl ... ok
test windows_proxy_command_quoting ... ok
test launches_session_on_localhost_with_command ... ok
test control_master_hint_and_remote_mode_reuses_socket ... ok
test options_and_messages_match_mosh_pl ... ok

test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.16s


shard conformance: all passed
```

## log-test-conformance-ubuntu-24.04: failures
```
```

## log-test-conformance-ubuntu-24.04 (last 80 lines)
```
Server now attached to client at 127.0.0.1:42243
test malformed_diffs_through_transport ... ok
test userstream_roundtrip ... ok
test complete_roundtrip ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.24s

== cargo test --release -p mosh-tests --test transport_roundtrip
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.97s
     Running tests/transport_roundtrip.rs (target/release/build/mosh-tests/f0793e52168424ac/out/transport_roundtrip-f0793e52168424ac)

running 5 tests
test instruction_wire_format ... ok
Server now attached to client at 127.0.0.1:47270
test malformed_fragments_are_errors ... ok
test malformed_packets_through_transport ... ok
test fragment_round_trip ... ok
test compressor_round_trip ... ok

test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s

== cargo test --release -p mosh-tests --test transport_sync
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 5.07s
     Running tests/transport_sync.rs (target/release/build/mosh-tests/a482b06b0773b31c/out/transport_sync-a482b06b0773b31c)

running 1 test
Server now attached to client at 127.0.0.1:60653
test transport_sync ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.00s

== cargo test --release -p mosh-tests --test udp_impair
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 5.71s
     Running tests/udp_impair.rs (target/release/build/mosh-tests/efe29f72bbdd5735/out/udp_impair-efe29f72bbdd5735)

running 6 tests
    Finished `release` profile [optimized] target(s) in 0.01s
test rebind_changes_source_port ... ok
test delay_applies_both_directions ... ok
test blackout_silences_then_resumes ... ok
test loss_half_each_direction ... ok
test reorder_delivers_out_of_sequence ... ok
test stats_and_sigterm ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 16.07s

== cargo test --release -p mosh-tests --test platform_tty
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 5.33s
     Running tests/platform_tty.rs (target/release/build/mosh-tests/418187eb625f8a63/out/platform_tty-418187eb625f8a63)

running 1 test
test raw_mode_resize_and_large_write_through_a_pty ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s

== cargo test --release -p mosh-tests --test launcher
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 5.91s
     Running tests/launcher.rs (target/release/build/mosh-tests/a065ba54ce21c254/out/launcher-a065ba54ce21c254)

running 9 tests
test launches_session_on_dual_stack_name ... ok
    Finished `release` profile [optimized] target(s) in 0.02s
test missing_server_is_reported ... ok
test numeric_addresses_resolve_the_same_in_both_paths ... ok
test launches_session_with_user_at_ip_literal ... ok
test proxy_resolves_canonical_name_like_mosh_pl ... ok
test windows_proxy_command_quoting ... ok
test launches_session_on_localhost_with_command ... ok
test options_and_messages_match_mosh_pl ... ok
test control_master_hint_and_remote_mode_reuses_socket ... ok

test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.16s


shard conformance: all passed
```

## log-test-scrollback-sh-ubuntu-24.04-arm: failures
```
```

## log-test-scrollback-sh-ubuntu-24.04-arm (last 80 lines)
```
PASS client=cxx server=cxx profile=clean scenario=colors seconds=1.4
PASS client=cxx server=cxx profile=clean scenario=vim seconds=2.2
PASS client=cxx server=cxx profile=loss5 scenario=seq seconds=0.9
PASS client=cxx server=cxx profile=clean scenario=resize seconds=1.3
PASS client=cxx server=cxx profile=loss5 scenario=colors seconds=1.3
PASS client=cxx server=cxx profile=loss5 scenario=wide seconds=1.0
PASS client=cxx server=cxx profile=loss5 scenario=vim seconds=2.3
PASS client=cxx server=cxx profile=loss5 scenario=resize seconds=1.3
PASS client=cxx server=cxx profile=loss30 scenario=seq seconds=3.6
PASS client=cxx server=cxx profile=loss30 scenario=colors seconds=5.1
PASS client=cxx server=cxx profile=blackout scenario=typing seconds=12.3
PASS client=cxx server=cxx profile=blackout scenario=wide seconds=13.0
PASS client=cxx server=cxx profile=blackout scenario=seq seconds=13.1
PASS client=cxx server=cxx profile=clean scenario=typing seconds=12.0
PASS client=cxx server=cxx profile=blackout scenario=resize seconds=13.3
PASS client=cxx server=cxx profile=blackout scenario=colors seconds=13.3
PASS client=cxx server=cxx profile=blackout scenario=vim seconds=14.2
PASS client=cxx server=cxx profile=rebind scenario=seq seconds=1.2
PASS client=cxx server=cxx profile=rebind scenario=wide seconds=1.2
PASS client=cxx server=cxx profile=rebind scenario=colors seconds=1.6
PASS client=cxx server=cxx profile=rebind scenario=resize seconds=1.5
PASS client=cxx server=cxx profile=loss5 scenario=typing seconds=12.1
PASS client=cxx server=cxx profile=rebind scenario=vim seconds=2.4
PASS client=cxx server=cxx profile=loss30 scenario=wide seconds=7.8
PASS client=cxx server=cxx profile=loss30 scenario=resize seconds=7.0
PASS client=cxx server=cxx profile=loss30 scenario=vim seconds=12.8
PASS client=cxx server=cxx profile=rebind scenario=typing seconds=12.3
PASS client=cxx server=cxx profile=loss30 scenario=typing seconds=17.2
interop: 30 cells, 30 passed, 0 failed, wall time 42s
== tests/scrollback.sh
scrollback: variants: clean loss30 vim clear altscreen resize shrink grow oldserver dropped startloss
scrollback: tmux 3.4
PASS clean (10 s): lines=50007 numbers=50000 first=1 last=50000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0
PASS loss30 (148 s): lines=50005 numbers=50000 first=1 last=50000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0
PASS vim (2 s): lines=6007 numbers=6000 first=1 last=6000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0
PASS clear (1 s): lines=3007 numbers=3000 first=1 last=3000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0
PASS altscreen (4 s): lines=6010 numbers=6000 first=1 last=6000 in_order=True duplicates=0 gaps=none notices=none prompts=3 other=0
PASS resize (3 s): lines=6008 numbers=6000 first=1 last=6000 in_order=True duplicates=0 gaps=none notices=none prompts=1 other=0
PASS shrink (2 s): lines=6008 numbers=6000 first=1 last=6000 in_order=False duplicates=6 (2978,2979,2980,2981,2982,2983) gaps=2995-3000 notices=none prompts=0 other=1
  unexpected line 3005: '29seq 3001 6000; echo DONE-SEQ'
PASS grow (2 s): lines=6002 numbers=5994 first=1 last=6000 in_order=True duplicates=0 gaps=2972-2977 notices=none prompts=1 other=0
PASS oldserver (1 s): alternate_on=1, notice shown, 24 lines on the main screen after exit, none from the session
PASS dropped (22 s): lines=2783 numbers=2777 first=1 last=200000 in_order=True duplicates=0 gaps=none notices=['197223 before #1536'] prompts=0 other=0; notice: ^[[2m[mosh: 197223 lines of history were dropped]^[[0m
PASS startloss (2 s): lines=3009 numbers=3000 first=1 last=3000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0; proxy: c2s forwarded=9 dropped=2 reordered=0 s2c forwarded=13 dropped=0 reordered=0
== tests/transport-impaired.sh
    Finished `release` profile [optimized] target(s) in 0.01s
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 5.92s
--- loss30-rebind: proxy --loss 0.30 --delay-ms 100 --jitter-ms 50 --reorder 0.10 --seed 7
control at 5s: rebind -> ok rebind port=40036
Server now attached to client at 127.0.0.1:41114
Server now attached to client at 127.0.0.1:40036
elapsed 10.42s; client: status=done elapsed_ms=10415 packets_received=19 acked_ts_advance=10026; server: packets_received=50 acked_ts_advance=9845 remote_addr=127.0.0.1:40036; state 6286 bytes
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.42s
proxy stats: c2s forwarded=50 dropped=12 reordered=5 s2c forwarded=19 dropped=9 reordered=1
PASS loss30-rebind: converged in 10.42s, 2 client address(es)
--- loss5: proxy --loss 0.05 --delay-ms 100 --jitter-ms 50 --reorder 0.10 --seed 7
Server now attached to client at 127.0.0.1:44856
elapsed 10.45s; client: status=done elapsed_ms=10447 packets_received=43 acked_ts_advance=10066; server: packets_received=71 acked_ts_advance=9913 remote_addr=127.0.0.1:44856; state 6182 bytes
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.45s
proxy stats: c2s forwarded=71 dropped=7 reordered=7 s2c forwarded=43 dropped=1 reordered=2
PASS loss5: converged in 10.45s, 1 client address(es)
--- loss30-blackout: proxy --loss 0.30 --delay-ms 100 --jitter-ms 50 --reorder 0.10 --seed 7
control at 4s: blackout 3000 -> ok
Server now attached to client at 127.0.0.1:47120
elapsed 10.80s; client: status=done elapsed_ms=10802 packets_received=9 acked_ts_advance=10779; server: packets_received=34 acked_ts_advance=9587 remote_addr=127.0.0.1:47120; state 6059 bytes
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.81s
proxy stats: c2s forwarded=34 dropped=48 reordered=5 s2c forwarded=9 dropped=5 reordered=0
PASS loss30-blackout: converged in 10.80s, 1 client address(es)
transport-impaired: all 3 runs passed
== tests/upstream-check.sh
upstream-check: client=cxx (/home/runner/src/mosh/src/frontend/mosh-client) server=cxx (/home/runner/src/mosh/src/frontend/mosh-server)
upstream-check: copying /home/runner/src/mosh to /home/runner/work/mosh-rs/mosh-rs/target/upstream-check/mosh
upstream-check: make -n -C src/frontend mosh-client mosh-server:
  make: Entering directory '/home/runner/work/mosh-rs/mosh-rs/target/upstream-check/mosh/src/frontend'
  make: 'mosh-client' is up to date.
  make: 'mosh-server' is up to date.
  make: Leaving directory '/home/runner/work/mosh-rs/mosh-rs/target/upstream-check/mosh/src/frontend'
upstream-check: make -q says both binaries are up to date
upstream-check: running make check (log: /home/runner/work/mosh-rs/mosh-rs/target/upstream-check/make-check.log)
```

## log-test-scrollback-sh-ubuntu-24.04: failures
```
```

## log-test-scrollback-sh-ubuntu-24.04 (last 80 lines)
```
PASS client=cxx server=cxx profile=clean scenario=colors seconds=1.7
PASS client=cxx server=cxx profile=clean scenario=vim seconds=2.3
PASS client=cxx server=cxx profile=clean scenario=resize seconds=1.3
PASS client=cxx server=cxx profile=loss5 scenario=seq seconds=1.0
PASS client=cxx server=cxx profile=loss5 scenario=colors seconds=1.5
PASS client=cxx server=cxx profile=loss5 scenario=wide seconds=1.1
PASS client=cxx server=cxx profile=loss5 scenario=vim seconds=2.5
PASS client=cxx server=cxx profile=loss5 scenario=resize seconds=1.4
PASS client=cxx server=cxx profile=loss30 scenario=seq seconds=3.8
PASS client=cxx server=cxx profile=loss30 scenario=colors seconds=3.9
PASS client=cxx server=cxx profile=blackout scenario=wide seconds=13.0
PASS client=cxx server=cxx profile=blackout scenario=typing seconds=13.1
PASS client=cxx server=cxx profile=loss30 scenario=wide seconds=3.5
PASS client=cxx server=cxx profile=blackout scenario=seq seconds=13.2
PASS client=cxx server=cxx profile=blackout scenario=colors seconds=13.4
PASS client=cxx server=cxx profile=blackout scenario=resize seconds=13.5
PASS client=cxx server=cxx profile=clean scenario=typing seconds=12.7
PASS client=cxx server=cxx profile=blackout scenario=vim seconds=14.4
PASS client=cxx server=cxx profile=rebind scenario=seq seconds=1.4
PASS client=cxx server=cxx profile=rebind scenario=colors seconds=1.7
PASS client=cxx server=cxx profile=rebind scenario=wide seconds=1.3
PASS client=cxx server=cxx profile=rebind scenario=vim seconds=2.5
PASS client=cxx server=cxx profile=rebind scenario=resize seconds=1.7
PASS client=cxx server=cxx profile=loss5 scenario=typing seconds=12.6
PASS client=cxx server=cxx profile=loss30 scenario=resize seconds=9.6
PASS client=cxx server=cxx profile=loss30 scenario=vim seconds=17.0
PASS client=cxx server=cxx profile=rebind scenario=typing seconds=12.8
PASS client=cxx server=cxx profile=loss30 scenario=typing seconds=15.8
interop: 30 cells, 30 passed, 0 failed, wall time 41s
== tests/scrollback.sh
scrollback: variants: clean loss30 vim clear altscreen resize shrink grow oldserver dropped startloss
scrollback: tmux 3.4
PASS clean (10 s): lines=50007 numbers=50000 first=1 last=50000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0
PASS loss30 (172 s): lines=50005 numbers=50000 first=1 last=50000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0
PASS vim (2 s): lines=6007 numbers=6000 first=1 last=6000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0
PASS clear (1 s): lines=3007 numbers=3000 first=1 last=3000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0
PASS altscreen (4 s): lines=6010 numbers=6000 first=1 last=6000 in_order=True duplicates=0 gaps=none notices=none prompts=3 other=0
PASS resize (3 s): lines=6008 numbers=6000 first=1 last=6000 in_order=True duplicates=0 gaps=none notices=none prompts=1 other=0
PASS shrink (2 s): lines=6008 numbers=6000 first=1 last=6000 in_order=False duplicates=6 (2978,2979,2980,2981,2982,2983) gaps=2995-3000 notices=none prompts=0 other=1
  unexpected line 3005: '29seq 3001 6000; echo DONE-SEQ'
PASS grow (2 s): lines=6002 numbers=5994 first=1 last=6000 in_order=True duplicates=0 gaps=2972-2977 notices=none prompts=1 other=0
PASS oldserver (1 s): alternate_on=1, notice shown, 24 lines on the main screen after exit, none from the session
PASS dropped (22 s): lines=2927 numbers=2921 first=1 last=200000 in_order=True duplicates=0 gaps=none notices=['197079 before #1673'] prompts=0 other=0; notice: ^[[2m[mosh: 197079 lines of history were dropped]^[[0m
PASS startloss (2 s): lines=3009 numbers=3000 first=1 last=3000 in_order=True duplicates=0 gaps=none notices=none prompts=0 other=0; proxy: c2s forwarded=9 dropped=2 reordered=0 s2c forwarded=14 dropped=0 reordered=0
== tests/transport-impaired.sh
    Finished `release` profile [optimized] target(s) in 0.02s
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.57s
--- loss30-rebind: proxy --loss 0.30 --delay-ms 100 --jitter-ms 50 --reorder 0.10 --seed 7
control at 5s: rebind -> ok rebind port=60063
Server now attached to client at 127.0.0.1:35907
Server now attached to client at 127.0.0.1:60063
elapsed 10.63s; client: status=done elapsed_ms=10624 packets_received=15 acked_ts_advance=10574; server: packets_received=50 acked_ts_advance=9697 remote_addr=127.0.0.1:60063; state 6322 bytes
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.63s
proxy stats: c2s forwarded=50 dropped=15 reordered=5 s2c forwarded=15 dropped=6 reordered=1
PASS loss30-rebind: converged in 10.63s, 2 client address(es)
--- loss5: proxy --loss 0.05 --delay-ms 100 --jitter-ms 50 --reorder 0.10 --seed 7
Server now attached to client at 127.0.0.1:51613
elapsed 10.42s; client: status=done elapsed_ms=10417 packets_received=43 acked_ts_advance=10037; server: packets_received=71 acked_ts_advance=9887 remote_addr=127.0.0.1:51613; state 6178 bytes
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.42s
proxy stats: c2s forwarded=71 dropped=7 reordered=7 s2c forwarded=43 dropped=1 reordered=2
PASS loss5: converged in 10.42s, 1 client address(es)
--- loss30-blackout: proxy --loss 0.30 --delay-ms 100 --jitter-ms 50 --reorder 0.10 --seed 7
control at 4s: blackout 3000 -> ok
Server now attached to client at 127.0.0.1:46140
elapsed 10.40s; client: status=done elapsed_ms=10397 packets_received=9 acked_ts_advance=10070; server: packets_received=34 acked_ts_advance=9832 remote_addr=127.0.0.1:46140; state 6036 bytes
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.40s
proxy stats: c2s forwarded=34 dropped=49 reordered=5 s2c forwarded=9 dropped=6 reordered=0
PASS loss30-blackout: converged in 10.40s, 1 client address(es)
transport-impaired: all 3 runs passed
== tests/upstream-check.sh
upstream-check: client=cxx (/home/runner/src/mosh/src/frontend/mosh-client) server=cxx (/home/runner/src/mosh/src/frontend/mosh-server)
upstream-check: copying /home/runner/src/mosh to /home/runner/work/mosh-rs/mosh-rs/target/upstream-check/mosh
upstream-check: make -n -C src/frontend mosh-client mosh-server:
  make: Entering directory '/home/runner/work/mosh-rs/mosh-rs/target/upstream-check/mosh/src/frontend'
  make: 'mosh-client' is up to date.
  make: 'mosh-server' is up to date.
  make: Leaving directory '/home/runner/work/mosh-rs/mosh-rs/target/upstream-check/mosh/src/frontend'
upstream-check: make -q says both binaries are up to date
upstream-check: running make check (log: /home/runner/work/mosh-rs/mosh-rs/target/upstream-check/make-check.log)
```

## log-test-server-ubuntu-24.04-arm: failures
```
```

## log-test-server-ubuntu-24.04-arm (last 80 lines)
```
   Compiling mosh v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/mosh)
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 18.90s
== cargo test --release -p mosh-tests --test server_e2e
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 4.24s
     Running tests/server_e2e.rs (target/release/build/mosh-tests/8f703e6ba4929419/out/server_e2e-8f703e6ba4929419)

running 4 tests
    Finished `release` profile [optimized] target(s) in 0.01s
test typing_and_resize ... ok
test command_output_and_exit ... ok
test network_timeout ... ok
test signal_timeout ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 22.78s

== cargo test --release -p mosh-tests --test detached_warning
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 4.13s
     Running tests/detached_warning.rs (target/release/build/mosh-tests/8539b8084c637dda/out/detached_warning-8539b8084c637dda)

running 2 tests
    Finished `release` profile [optimized] target(s) in 0.01s
no server running on /tmp/mosh-rs-utmp-cxx-7255.sock
no server running on /tmp/mosh-rs-utmp-rust-7255.sock
test detached_session_is_reported has been running for over 60 seconds
test utmp_records_match_upstream has been running for over 60 seconds
test utmp_records_match_upstream ... ok
test detached_session_is_reported ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 94.37s

== cargo test --release -p mosh-tests --test scrollback_server
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.21s
     Running tests/scrollback_server.rs (target/release/build/mosh-tests/9bebe3cfdfe45ad9/out/scrollback_server-9bebe3cfdfe45ad9)

running 13 tests
test capability_wire_format ... ok
    Finished `release` profile [optimized] target(s) in 0.01s
test clear_keeps_the_screen_as_history ... ok
test alternate_screen_is_not_captured ... ok
udp-impair stats: c2s forwarded=84 dropped=4 reordered=0 s2c forwarded=127 dropped=112 reordered=0
test live::rust_server_blackout_10s ... ok
Contents: ' ̂' [0xc2, 0xa0, 0xcc, 0x82] (4) vs. ' ̂' [0xcc, 0x82] (2)
fallback: 0 vs. 1
Contents: ' ̂' [0xc2, 0xa0, 0xcc, 0x82] (4) vs. ' ̂' [0xcc, 0x82] (2)
fallback: 0 vs. 1
Contents: ' ̂' [0xc2, 0xa0, 0xcc, 0x82] (4) vs. ' ̂' [0xcc, 0x82] (2)
fallback: 0 vs. 1
Contents: ' ̂' [0xc2, 0xa0, 0xcc, 0x82] (4) vs. ' ̂' [0xcc, 0x82] (2)
fallback: 0 vs. 1
test live::cxx_server_ignores_capability ... ok
test partial_scroll_region_is_not_captured ... ok
test old_peer_diffs_unchanged ... ok
test seq_50000_random_snapshots ... ok
test seq_with_resizes ... ok
test small_backlog_drops_oldest_unpublished ... ok
test rendered_lines_match_upstream_cells ... ok
test live::rust_server_clean ... ok
test live::rust_server_loss30_delay100 has been running for over 60 seconds
udp-impair stats: c2s forwarded=17 dropped=11 reordered=0 s2c forwarded=135 dropped=45 reordered=0
test live::rust_server_loss30_delay100 ... ok

test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 72.17s

== cargo test --release -p mosh-tests --test scrollback_hostile
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 3.87s
     Running tests/scrollback_hostile.rs (target/release/build/mosh-tests/4217b64620c38d84/out/scrollback_hostile-4217b64620c38d84)

running 1 test
    Finished `release` profile [optimized] target(s) in 0.01s
test hostile_history_lines_stay_bounded ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 21.14s


shard server: all passed
```

## log-test-server-ubuntu-24.04: failures
```
```

## log-test-server-ubuntu-24.04 (last 80 lines)
```
   Compiling mosh v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/crates/mosh)
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 36.86s
== cargo test --release -p mosh-tests --test server_e2e
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.84s
     Running tests/server_e2e.rs (target/release/build/mosh-tests/5ac3f4eeb61b50a3/out/server_e2e-5ac3f4eeb61b50a3)

running 4 tests
    Finished `release` profile [optimized] target(s) in 0.03s
test typing_and_resize ... ok
test command_output_and_exit ... ok
test network_timeout ... ok
test signal_timeout ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 22.93s

== cargo test --release -p mosh-tests --test detached_warning
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.60s
     Running tests/detached_warning.rs (target/release/build/mosh-tests/36385f80ad565aef/out/detached_warning-36385f80ad565aef)

running 2 tests
    Finished `release` profile [optimized] target(s) in 0.02s
no server running on /tmp/mosh-rs-utmp-cxx-7591.sock
no server running on /tmp/mosh-rs-utmp-rust-7591.sock
test detached_session_is_reported has been running for over 60 seconds
test utmp_records_match_upstream has been running for over 60 seconds
test utmp_records_match_upstream ... ok
test detached_session_is_reported ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 94.30s

== cargo test --release -p mosh-tests --test scrollback_server
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 9.98s
     Running tests/scrollback_server.rs (target/release/build/mosh-tests/fc7aea9788d3a4e6/out/scrollback_server-fc7aea9788d3a4e6)

running 13 tests
test capability_wire_format ... ok
    Finished `release` profile [optimized] target(s) in 0.03s
test alternate_screen_is_not_captured ... ok
test clear_keeps_the_screen_as_history ... ok
udp-impair stats: c2s forwarded=84 dropped=4 reordered=0 s2c forwarded=129 dropped=120 reordered=0
test live::rust_server_blackout_10s ... ok
Contents: ' ̂' [0xc2, 0xa0, 0xcc, 0x82] (4) vs. ' ̂' [0xcc, 0x82] (2)
fallback: 0 vs. 1
Contents: ' ̂' [0xc2, 0xa0, 0xcc, 0x82] (4) vs. ' ̂' [0xcc, 0x82] (2)
fallback: 0 vs. 1
Contents: ' ̂' [0xc2, 0xa0, 0xcc, 0x82] (4) vs. ' ̂' [0xcc, 0x82] (2)
fallback: 0 vs. 1
Contents: ' ̂' [0xc2, 0xa0, 0xcc, 0x82] (4) vs. ' ̂' [0xcc, 0x82] (2)
fallback: 0 vs. 1
test live::cxx_server_ignores_capability ... ok
test partial_scroll_region_is_not_captured ... ok
test old_peer_diffs_unchanged ... ok
test seq_50000_random_snapshots ... ok
test seq_with_resizes ... ok
test small_backlog_drops_oldest_unpublished ... ok
test rendered_lines_match_upstream_cells ... ok
test live::rust_server_clean ... ok
test live::rust_server_loss30_delay100 has been running for over 60 seconds
udp-impair stats: c2s forwarded=17 dropped=11 reordered=0 s2c forwarded=135 dropped=45 reordered=0
test live::rust_server_loss30_delay100 ... ok

test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 72.27s

== cargo test --release -p mosh-tests --test scrollback_hostile
   Compiling mosh-tests v0.1.4 (/home/runner/work/mosh-rs/mosh-rs/tests)
    Finished `release` profile [optimized] target(s) in 6.18s
     Running tests/scrollback_hostile.rs (target/release/build/mosh-tests/e2705e256aa72754/out/scrollback_hostile-e2705e256aa72754)

running 1 test
    Finished `release` profile [optimized] target(s) in 0.02s
test hostile_history_lines_stay_bounded ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 21.27s


shard server: all passed
```
