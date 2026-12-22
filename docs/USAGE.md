# Using mosh-rs

mosh-rs has the three programs of mosh with the same names and flags, and adds some flags of its own.
Existing scripts still work, apart from the differences listed in [Known limitations](#known-limitations).

```sh
mosh user@host                      # connect; type Ctrl-^ then . to quit
mosh host -- tmux attach            # run a command instead of a login shell
mosh --ssh="ssh -p 2222" host       # custom ssh command
mosh -p 60001 host                  # pin the server's UDP port (or a range: 60000:60010)
mosh --predict=always host          # local echo even on fast links
mosh --local 127.0.0.1              # run mosh-server locally, without ssh (takes an IP address, not a name)
mosh --scrollback host              # keep the session's output in your terminal's history (needs a mosh-rs server)
```

As in upstream, the escape key is Ctrl-^.
Ctrl-^ then `.` ends the session, Ctrl-^ then `d` leaves it running, and on Unix Ctrl-^ then Ctrl-Z suspends the client.
Most terminals produce Ctrl-^ when you press Ctrl+6 or Ctrl+Shift+6, and `MOSH_ESCAPE_KEY` changes it.

## Sessions

```sh
mosh host                 # start a session
mosh --ls host            # list your sessions on the host
mosh --attach host        # go on with the one you typed into last
mosh --attach host 2      # go on with number 2
mosh --kill host 2        # end number 2; asks first if a client is attached
```

A session stays when you close the window, shut the computer down, stop the client with plain `kill`, or type Ctrl-^ `d`.
It also stays when the computer crashes, runs out of battery or is lost.
It ends with its program, with Ctrl-^ `.`, with `--kill`, and when the server restarts.
`--attach` works from any computer that can log in to the host with ssh as the same user, and brings back the screen, colors, title and modes.
The client that had the session before is told and ends.

After Ctrl-^ `d`, mosh prints the command that comes back.
When you start a new session with a login shell, mosh says how many others are still running there without a client.
If you started a session with `--server`, give the same `--server` to `--ls`, `--attach` and `--kill`.

## Networks that block UDP

```sh
mosh host                   # UDP, and ssh if the server does not answer
mosh --relay=always host    # ssh from the start, never UDP
mosh --relay=never host     # UDP only, as in mosh 1.4
mosh --relay-server=~/.local/bin/mosh-server host   # if the sessions there run a stock server
```

The same encrypted packets travel through ssh to `mosh-server relay` on the host.
In the default mode, mosh keeps trying UDP and returns to it when it works again.
The window title starts with `[mosh over ssh]` meanwhile.
[Known limitations](#known-limitations) says when a key or an agent is needed.

## Installing the server on first connect

```sh
mosh user@host                    # on a host without mosh-server: asks first
mosh --install-server user@host   # says yes in advance
```

mosh installs the server of its own version as `~/.local/bin/mosh-server`, without root, and connects.
Your computer downloads it with `curl` or `wget` and sends it through a second ssh login, so the host needs no internet access.
An existing file is never replaced, so mosh does not update the server later; delete the file and connect again for that.
It works for Linux (x86_64, arm64, ARMv7, ARMv6) and macOS hosts.
If mosh's input is not a terminal, it asks nothing and prints the command to run.
With `--server`, `--ls`, `--attach` or `--kill`, mosh does not offer this.

A release build of `mosh` checks the server against a SHA-256 built into it.
A `mosh` built from source (cargo, AUR, COPR) checks the `.sha256` file next to the download, which finds a damaged file but not a replaced release.

## Notifications, keys and colors

A notification from a program on the server (OSC 9, 777 or 99, for example "build done") is passed to your terminal.
The newest eight that were sent while you were offline arrive when you are back.
`--notify=MODE` picks how (`auto`, `off`, `bell`, `osc9`, `osc777`, `osc99`), and `--notify-command=PROGRAM` runs a local program for each notification and bell.
Inside tmux, the notification itself needs `set -g allow-passthrough on`.
`mosh --ls` shows the last one that you have not answered with a key, below its session.

Programs that use the kitty keyboard protocol or xterm's modifyOtherKeys get keys such as Shift+Enter, if your terminal has them.
`--keyboard=off` stops mosh asking your terminal for these modes and its colors.

## Flags

These are the most used flags, and `mosh --help` lists every option:

| Flag | Meaning |
| --- | --- |
| `--server=COMMAND` | mosh-server command on the remote host (default: the first `mosh-server` on the `PATH` or in the [three folders](INSTALL.md#linux-archives) mosh looks in) |
| `--ssh=COMMAND` | ssh command used to start the server (default `ssh`) |
| `-p`, `--port=PORT[:PORT2]` | server-side UDP port or range |
| `--predict=adaptive\|always\|never\|experimental` | local echo mode (`-a` is `always`, `-n` is `never`) |
| `--no-init` | do not send the terminal initialization string |
| `--local` | run mosh-server locally without ssh |
| `-4`, `-6` | IPv4 only, IPv6 only |
| `--scrollback` | keep the session's output in the local terminal's history; needs a mosh-rs server, falls back to upstream behavior with a notice otherwise (new in mosh-rs) |

On the server, `mosh-server new --scrollback MIB` caps how much undelivered history it holds (default 32 MiB, and `0` turns capture off).

## ssh ControlMaster

In the default mode the launcher learns the server's address through a fake `ProxyCommand`.
That needs a fresh ssh connection, so your open ControlMaster socket goes unused (upstream [mobile-shell/mosh#24](https://github.com/mobile-shell/mosh/issues/24)) and every session authenticates again.
With `--experimental-remote-ip=remote` the launcher asks the server for the address instead (`$SSH_CONNECTION`) and reuses a ControlMaster socket from `~/.ssh/config`, so later sessions open without logging in:

```
Host myhost
    ControlMaster auto
    ControlPersist 10m
    ControlPath ~/.ssh/cm-%C
```

```sh
mosh --experimental-remote-ip=remote myhost
```

One catch is that `remote` reports the address the server sees, which is wrong behind port-forwarding NAT.
`--experimental-remote-ip=local` resolves the name on your side and can also reuse the socket.
If a master socket is open and you use the default mode, mosh-rs prints a one-line hint naming the option.

## Environment variables

| Variable | Meaning |
| --- | --- |
| `MOSH_KEY` | session key passed from the launcher to `mosh-client`; removed from the environment once read |
| `MOSH_PREDICTION_DISPLAY` | default prediction mode (`adaptive`, `always`, `never`, `experimental`) |
| `MOSH_ESCAPE_KEY` | the client's escape key (default Ctrl-^) |
| `MOSH_RELAY` | default for `--relay` (`auto`, `always`, `never`; only in mosh-rs) |

## Scrollback

Upstream mosh has no scrollback because the client switches the local terminal to the alternate screen and the server throws away rows that scroll off.
With `mosh --scrollback` and a mosh-rs server, the server records every row that leaves the top of the screen, plus the rows on screen when a program clears it.
It sends them in a new protobuf field that upstream peers ignore, and the client writes them into your terminal's normal history, so the mouse wheel and your terminal's search work as they do over ssh.
Full-screen programs like vim and less run in your terminal's own alternate screen.
Nothing they draw enters history, and the screen from before them comes back when they exit.

The screen is always current, but on a large burst history can lag behind.
5000 lines arrive in about 1.5 seconds on a fast network, and in about 4 seconds at 100 ms round trip with 5% loss ([comparison](COMPARISON.md)).
The server limits how much history is on the way, so that it survives packet loss and does not hold up your typing.
The remote program is never paused to wait for history.
If more than 32 MiB of history is waiting (say your laptop sleeps during a long build), the oldest undelivered lines are dropped and a dim line in your history says how many.
There is one known limit: changing the window height can lose or repeat a few rows, because terminals keep the bottom of the screen on resize while mosh's emulator keeps the top.
If you come back to such a session with `--attach --scrollback`, up to 1 MiB of its earlier history is sent again.
Against an upstream server, `--scrollback` falls back to normal mosh behavior and shows the notice "mosh: Server does not support scrollback; using the alternate screen."

`ssh host mosh-server --version` prints `mosh-server (mosh-rs ...)` if the server is from mosh-rs.
If another one comes first there, name the mosh-rs one: `mosh --scrollback --server=/path/to/mosh-server host`.

## Windows

The Windows client puts the console into VT mode.
Keys then arrive as the same bytes a Unix terminal sends, so there is no key translation layer.
It starts the server with the `ssh.exe` that ships with Windows 10 and later, and assumes `TERM=xterm-256color` when TERM is unset, which it normally is on Windows.
`mosh.exe` and `mosh-client.exe` link the C runtime statically and import only DLLs that ship with Windows, so they run on a clean install without the Visual C++ redistributable.

The client was tested by hand with 0.1 versions in Windows Terminal on an ARM64 Windows 11 laptop (the x86_64 build under emulation) against a Linux server ([INTERVENTIONS.md](../INTERVENTIONS.md)).
With 0.2, closing the Windows Terminal window, coming back with `--attach`, `--ls` and `--kill` were tried by hand there with the native ARM64 build.
Connecting, typing, `ls --color`, vim, UTF-8 output, Ctrl-C, resizing and quitting all worked.
The session stayed live when Wi-Fi was turned off and back on.
Sleep and wake was tested on 2026-10-13 with `top` running, and after a minute asleep the session was live and `top` kept updating.
While `top` redrew, `mosh-client.exe` used 0.1% of one core and 14.7 MB of memory, measured over 60 seconds.

## What needs mosh-rs on the server

With a stock mosh 1.4 `mosh-server`, a mosh-rs client connects as usual, with these limits:

- **Sessions** need mosh-rs 0.2 on the server; a session that an older server started cannot be listed or attached to.
  With such a server, `--ls`, `--attach` and `--kill` say so and stop.
  Closing the window ends the session, as in mosh, and Ctrl-^ `d` only shows a notice.
- **Running over ssh** needs mosh-rs 0.2 on your computer and, on the host, the `mosh-server` of mosh-rs 0.2 to carry the packets.
  The session itself may run a stock or older server if `--relay-server` names the mosh-rs 0.2 one.
  Without that program, a network that blocks UDP still gives no session, and mosh says why.
- **Notifications, the extended keys, the text styles and color queries** need mosh-rs 0.2 on both ends.
- **Scrollback** needs a mosh-rs server.
  With a stock one, mosh shows a notice and keeps no history.
- **Installing the server** happens only when mosh finds no `mosh-server` on the host.
  A stock server on the host's `PATH` is used instead of a mosh-rs one in `~/.local/bin`, so name the mosh-rs one with `--server`.

A mosh 1.4.0 client can attach to a session of a mosh-rs 0.2 server with `mosh --server='mosh-server attach 2' host`.
Closing that client ends the session.

## Known limitations

- Young project (v0.2) with no independent security audit yet.
- A session you left has no time limit, unless the server sets `MOSH_SERVER_NETWORK_TMOUT`.
  Where logind has `KillUserProcesses=yes`, it ends when you log out of the host; [`man mosh-server`](../man/mosh-server.1) shows how to keep it.
- Running over ssh: only the ssh login that starts the session can ask for a password.
  On Linux and macOS, that connection normally stays open for 15 seconds, so a network that blocks UDP from the start needs no second login.
  A connection that mosh opens later needs a key or an agent, and on Windows mosh always opens a new one.
  On a server that is not Linux, `mosh-server relay` cannot check who owns the port, so it can reach other UDP services on that host.
- Windows: there is no job control, so Ctrl-^ Ctrl-Z does not suspend the client; the Ctrl-Z goes to the remote shell (use `fg` there to resume a stopped program).
- `mosh-server` is Unix-only, as in upstream.
- `--bind-server` takes only `ssh` or `any`; the IP address form (`--bind-server=192.0.2.1`) is not supported and stops with "is not supported (use ssh or any)".
- `--l`, `--i` and `--in` are no longer accepted as short forms of `--local` and `--init`.
- `mosh --version` and the programs' `--version` name mosh-rs (`mosh-rs 0.2.0 [build 0.2.0]`), not mosh 1.4.0, so a script that checks for upstream's version string sees a different one.
- Login records (what `who` shows, and the "You have a detached Mosh session" warning at the next login) are written through libutempter's helper program, as upstream does through the library.
  On a server without libutempter's helper (the `libutempter0` package on Debian and Ubuntu, `libutempter` on Fedora and Arch), `mosh-server` writes none, like an upstream `mosh-server` built without utempter.
- An unknown `TERM` falls back to xterm's capabilities, where upstream's client refuses to start.
- Clipboard: a program on the server can write to your local clipboard (OSC 52) if your terminal allows it, up to about 24 KB of text per copy; a longer copy is dropped.
  With mosh 1.4.0 at either end, its limit of about 12 KB applies.
- No X forwarding, port forwarding, or SOCKS; mosh never had them.
