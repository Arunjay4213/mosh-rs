# Comparing mosh-rs with other remote shells

One command measures mosh-rs, mosh 1.4, OpenSSH, tssh with tsshd (QUIC and KCP), Eternal Terminal, osewa and koh on the same machine, over the same simulated networks.

```sh
tools/compare/run.py --short               # a few minutes, one repeat: does everything work?
tools/compare/run.py                       # everything, about an hour on 8 CPUs
tools/compare/run.py --mosh-rs DIR --label "v0.2 at abc1234"   # another build of mosh-rs
tools/compare/run.py --tools mosh-rs,mosh-rs:old --build old=DIR --jobs echo   # before and after
tools/compare/run.py --tools mosh,mosh-rs --nets 100ms --jobs speed
tools/compare/report.py results/NAME       # writes report.md again from the raw samples
```

It needs Linux, docker, passwordless sudo (for `nsenter`), Python 3 and Rust.
`DIR` holds `mosh`, `mosh-client` and `mosh-server` that run on Ubuntu 24.04; without `--mosh-rs` it builds this tree's static release.
Raw samples and the report go to `tools/compare/results/`.

## How it works

- Each tool on each network gets three new containers: a client, a router and a server.
  They start with no network, and veth pairs are made inside them, so nothing touches the host's network and no tool can reach the internet.
- The router's queueing disciplines (netem, tbf) are the bad network, applied in each direction.
  Segmentation offload is off, so one lost packet is one packet and not a 64 kB segment.
- The other tools are installed only in the image, from their official releases, at the versions pinned in `Dockerfile`.
  They get a throwaway ssh key and see nothing of the host but this directory's `inner/` and the mosh-rs build, read-only.
- `inner/driver.py` is the user and the terminal. It runs the tool on a pty, answers terminal queries, types, and notes when things appear.
- `inner/app.py` is the program on the server. For every key it draws the letter, which local echo can predict, and a symbol that stands for the key's number, which nothing can predict.
  So one keystroke gives two separate times: when the user saw the letter, and when the server's answer arrived.
  A letter counts as "early" (local echo) only if it appeared in less than 90% of the network's round trip, when the server cannot have answered yet.
- Repeats run in separate containers and in mixed order. The work is split into five rounds, and `/tmp/mosh-heavy.lock` is held for one round at a time, so other jobs can run in between.
  The report records the load average, how many repeats each measurement got, and any that are missing.
- Most jobs wait for a slow network or a timer, so three labs per CPU run at the same time.
  Heavy output, scrollback and everything without network delay need CPU and run after them, one lab per CPU.
- `JOBS` in `run.py` sets the repeats: 2 or 3 where the results hardly vary, up to 8 where luck decides (packet loss, and where a tool is in its keepalive cycle).
  For the same reason the length of an outage differs by repeat (60 to 70 s), and is the same for every tool.
- The "local" row is the same measurement with no network and no remote shell, taken among the others: the error of the harness itself under that load.

## Networks

| Name | Round trip | Loss, each way | Link |
| --- | --- | --- | --- |
| clean | 0 | 0 | unlimited |
| 100ms | 100 ms | 0 | unlimited |
| 100ms-5% | 100 ms | 5% | unlimited |
| 300ms-20% | 300 ms | 20% | unlimited |
| narrow | 100 ms | 0 | 256 kbit/s with a 64 kB buffer (2 s), heavy output only |
| slow | 100 ms | 0 | 1 Mbit/s with a 256 kB buffer (2 s) |

## How each tool is set up

`tools.py` has the exact commands. All defaults are kept unless listed here.

- ssh, mosh, mosh-rs: `ssh server`, `mosh server`. `mosh-rs --scrollback` is measured separately, because it is an option.
- tssh: its README offers `--udp` (QUIC) and `--kcp` ("latency-sensitive users"), so both are measured.
  The killed-client test uses `--attach`, and the UDP-blocked test also tries `UdpProxyMode TCP`, as documented.
- Eternal Terminal: the shipped `/etc/et.cfg`, telemetry off. The killed-client test uses `--name` and `--attach`.
- osewa: installed on the server by `osewa login`, update checks off. Sessions open with `attach --new`.
  The killed-client test returns with `--take`, because a killed client owns the session for 30 s more.
- koh: `connect --session`, its mosh-like mode, with a direct address and no relay.

## What to keep in mind when reading the results

- osewa and koh have a server that is always running and a key that was exchanged once, so opening a session needs no ssh login.
  The others log in through ssh each time, which is most of their connect time.
- koh can use iroh's public relays when UDP is blocked. `koh serve` has no option for a private relay, so that cannot be tried without the internet and is not measured.
- OpenSSH since 9.5 sends keystrokes on a 20 ms grid to hide their timing (`ObscureKeystrokeTiming`), which adds some milliseconds and many packets.
- Eternal Terminal checks for a dead connection only after 5 s without typing, so how the user types changes how fast it recovers.
- After an address change the old interface is down, as when a laptop leaves Wi-Fi. There is no NAT in the path.
- A tool that waits for its next keepalive to notice a network change is fast or slow by luck. Read the lowest and highest value there, not only the median.
- "Typing while the program prints" uses text that packs about 3 to 1, like a log, because some tools compress.
- Everything runs on one machine: absolute CPU-bound numbers (connecting on the clean network) are this machine's.
