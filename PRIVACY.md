# Privacy policy

This policy covers the `mosh`, `mosh-client` and `mosh-server` programs built from this repository (mosh-rs).
It applies to every platform.
It describes version 0.2.0; earlier versions have no session sockets, do not run sessions over ssh and do not install the server.
Last updated: 2026-12-22.

## Summary

mosh-rs has no telemetry, no analytics, no crash reporting, no update check and no account.
The publisher of mosh-rs receives no data from the programs.
The programs talk to the remote host that you name on the command line.
The one exception is the download of `mosh-server` from GitHub, which happens only if you agree to install it on a host.

## What the programs process

mosh-rs is a remote-shell client and server.
To do its job it processes:

- the keystrokes you type and the window size of your terminal, which the client sends to the server;
- the screen contents of your remote session, which the server sends to the client, with the window title, text that a program puts on the clipboard, and notifications that programs send;
- the host name, user name, ports and options you give on the command line;
- your locale settings and what your terminal can do (number of colors, extended keys, foreground and background color), which go to the server;
- a random session key that the server creates for each session, and a new one for each client that attaches to it later.

None of this is collected by, or sent to, the publisher.

## Where data is sent

- **Login.** The `mosh` launcher starts your system's `ssh` program (Windows OpenSSH on Windows) to log in to the remote host and start `mosh-server` there.
  In the default mode the launcher itself opens the TCP connection to that host that `ssh` then uses.
  `mosh --attach` logs in the same way; `mosh --ls` and `mosh --kill` only run `ssh`.
- **Session over UDP.** After login, `mosh-client` and `mosh-server` exchange UDP packets directly between your computer and the remote host.
  Every packet is encrypted and authenticated with AES-128 in OCB3 mode, using the session key.
- **Session over ssh.** When the server does not answer over UDP, `mosh-client` starts `ssh` to the same host by itself and sends the same encrypted packets through it.
  This can happen at any time during a session, and more than once.
  On the host, `mosh-server relay` passes the packets to the session on that host.
  `--relay=never` turns this off.
- **Download of the server.** If the remote host has no `mosh-server`, the launcher can install one.
  It does this only after you say yes to its question, or if you gave `--install-server`.
  Your computer then runs `curl` or `wget` to download the release archive of mosh-rs from GitHub (`https://github.com/Arunjay4213/mosh-rs/releases`), and sends the server to the host through `ssh`.
  A `mosh` that was built from source also downloads the archive's `.sha256` file.
  GitHub sees what it sees for any download: your IP address, the program that downloads, and the file name, which holds the mosh-rs version and the remote host's type of system.
  The request does not name the remote host or you.
  If you set `MOSH_RS_RELEASES_URL`, the download comes from that address instead.
- **Nothing else.** The programs open no other connection to another computer.
  They use some connections inside your own computer, to pass data between their own parts.
  Your system resolves the host name through its normal DNS settings, as it does for any program.

`ssh`, `curl` and `wget` follow their own configuration, for example a jump host or a proxy.
With `--notify-command`, the client starts the program you name for each notification and bell, and gives it the text and the host name; what that program does is up to it.

The remote host is a computer you choose.
Its operator can see what you do there, as with any remote login, and this policy does not cover that host or its operator.

## Credentials

mosh-rs never reads, stores or transmits your passwords, SSH keys or passphrases.
Authentication is done entirely by your system's `ssh` program, under its own configuration.
`mosh-server` prints the session key once over the SSH connection.
The launcher passes it to `mosh-client` in the `MOSH_KEY` environment variable, which the client removes from its environment as soon as it has read it.
Both ends keep the key only in memory.
The client discards it when it ends, and the server when the session ends, or earlier if another client has taken over.

## What is stored on your computer

The programs write no logs, no configuration and no session contents to disk.
Session contents are held in memory while the client runs.

During a login on Linux and macOS, two temporary files are used, in `$XDG_RUNTIME_DIR` or else in `~/.ssh`:

- a socket named `mosh-` and 16 random characters, through which a second `ssh` can use the first connection.
  `ssh` removes it when it closes that connection: 15 seconds after its last use.
- a file with the same name and `.log`, for the address of the host, or the error message if the connection fails.
  It is removed as soon as the connection is being made.
  If the login is interrupted before that, an empty file can stay behind; you can delete it.

Before that, the launcher checks with a socket of its own, which it removes at once, whether a socket can be made there.

None of these is made on Windows, or with `--relay=never`, `--local`, `--experimental-remote-ip=local` or `--experimental-remote-ip=remote`.
The server program that `--install-server` downloads is held in memory and not saved on your computer.
`ssh`, `curl` and `wget` may write files of their own, such as ssh's list of known hosts.

Some data goes to your terminal program, which decides with its own settings how long it keeps it and whether it saves it to disk:

- With `--scrollback`, lines that scroll off the top of the remote screen are written to your terminal's own scrollback history.
  Without it, no history is kept.
- Notifications from remote programs are passed to your terminal, which may show them on your desktop. `--notify=off` stops that.
- Text that a remote program copies is passed to your terminal, which may put it on your clipboard.

## What is stored on the remote host

While a session runs, `mosh-server` holds in memory the current screen, the window title, up to eight notifications that the client has not received, and the last notification you have not answered.
If a client asked for `--scrollback`, it also holds history lines that the client has not yet received, up to a limit (32 MiB by default, set with `mosh-server new --scrollback MIB`), and up to 1 MiB of the newest lines that it has received, for a client that attaches later.
All of this is discarded when the session ends.

A session does not end when you close the window, shut your computer down or type Ctrl-^ `d`.
It goes on, with its screen in memory, until its program ends, you end it with Ctrl-^ `.` or `mosh --kill`, or the host stops it.
`mosh --ls` lists your sessions on a host.

`mosh-server` creates these files:

- The directory `/tmp/mosh-rs-UID`, where UID is your user number on the host (in Termux it is in `$TMPDIR`), or the directory that `MOSH_SERVER_SOCKET_DIR` names.
  Only your user can open it.
  It holds one socket for each running session, named by the session's number, and a file `last` with the number given out last.
  Through the socket, `mosh-server ls`, `attach` and `kill` ask the session for its state, size, times, title, program name and last notification, or for a new key.
  The socket is removed when the session ends; if the session was killed, the next of these commands or the next new session removes it.
  The directory and the file `last` stay until you or the system empty `/tmp`.
- If you let mosh install the server: `~/.local/bin/mosh-server`, and the directory `~/.local/bin` if it does not exist.
  A temporary file `.mosh-server.` and six random characters in the same directory is removed when the installation ends.
  The installed server stays until you delete it.

As upstream mosh does, `mosh-server` adds a login record (utmp) on Linux hosts that have the utempter helper program, so that tools such as `who` list the session.
The record holds your user name on that host, the terminal name, the number of the `mosh-server` process and, while a client is connected, the address it connects from.
It is removed when the session ends.
Any other logging on the remote host, such as the SSH server's own logs, belongs to that host and its operator.

## Retention and deletion

After a session has ended, only the files named above remain: `/tmp/mosh-rs-UID` with the file `last`, and a server that you let mosh install.
Neither holds session contents, and you can delete both when no session is running.
To remove scrollback that your terminal kept, clear or close that terminal.
To remove mosh-rs itself, uninstall it with the tool you installed it with, and delete `~/.local/bin/mosh-server` on the hosts where mosh installed it.

## Sharing

mosh-rs sends no data to the publisher.
GitHub shows the publisher how often each release file was downloaded, but not by whom.
The only third party it contacts is the download site, as described under [Where data is sent](#where-data-is-sent).

## Downloads and the project site

Installing or updating mosh-rs downloads files from the place you install from, such as GitHub Releases, crates.io or a package manager.
Those services, and the issue tracker on GitHub, have their own privacy policies.

## Changes and contact

Changes to this policy are made in this file, and its history is public in this repository.
Questions go to the [issue tracker](https://github.com/Arunjay4213/mosh-rs/issues).
Security problems go through [SECURITY.md](SECURITY.md).
