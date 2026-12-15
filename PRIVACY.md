# Privacy policy

This policy covers the `mosh`, `mosh-client` and `mosh-server` programs built from this repository (mosh-rs).
It applies to every release and every platform.
Last updated: 2026-12-14.

## Summary

mosh-rs has no telemetry, no analytics, no crash reporting, no update check and no account.
The publisher of mosh-rs receives no data from the programs.
The programs talk only to the remote host that you name on the command line.

## What the programs process

mosh-rs is a remote-shell client and server.
To do its job it processes:

- the keystrokes you type and the window size of your terminal, which the client sends to the server;
- the screen contents of your remote session, which the server sends to the client;
- the host name, user name, ports and options you give on the command line;
- a random session key that the server creates for each session.

None of this is collected by, or sent to, the publisher or any third party.

## Where data is sent

- **Login.** The `mosh` launcher starts your system's `ssh` program (Windows OpenSSH on Windows) to log in to the remote host and start `mosh-server` there.
  The launcher may also open a TCP connection to that host to choose which of its addresses to use.
- **Session.** After login, `mosh-client` and `mosh-server` exchange UDP packets directly between your computer and the remote host.
  Every packet is encrypted and authenticated with AES-128 in OCB3 mode, using the session key.
- **Nothing else.** The programs open no other network connection.
  Your system resolves the host name through its normal DNS settings, as it does for any program.

The remote host is a computer you choose.
Its operator can see what you do there, as with any remote login, and this policy does not cover that host or its operator.

## Credentials

mosh-rs never reads, stores or transmits your passwords, SSH keys or passphrases.
Authentication is done entirely by your system's `ssh` program, under its own configuration.
The session key is printed once by `mosh-server` over the SSH connection, passed to `mosh-client` in the `MOSH_KEY` environment variable, removed from the environment as soon as it is read, kept only in memory, and discarded when the session ends.

## What is stored on your computer

The client writes no files, no logs and no configuration.
Session contents are held in memory while the session runs.

With the optional `--scrollback` flag, lines that scroll off the top of the remote screen are written to your local terminal, so they appear in that terminal's own scrollback history.
How long your terminal keeps that history, and whether it saves it to disk, is decided by your terminal program and its settings, not by mosh-rs.
Without `--scrollback`, no history is kept.

## What is stored on the remote host

`mosh-server` writes no files of its own.
While a session runs, it holds the current screen in memory.
With `--scrollback`, it also holds history lines that the client has not yet received, up to a limit (32 MiB by default, set with `mosh-server new --scrollback MIB`).
All of this is discarded when the session ends.

As upstream mosh does, `mosh-server` adds a login record (utmp) on the remote host while the session is active, on systems that support it, so that tools such as `who` list the session.
The record holds your user name on that host, the terminal name and the address you connected from.
It is removed when the session ends.
Any other logging on the remote host, such as the SSH server's own logs, belongs to that host and its operator.

## Retention and deletion

mosh-rs retains nothing after a session ends, on either side.
To remove scrollback that your terminal kept, clear or close that terminal.
To remove mosh-rs itself, uninstall it with the tool you installed it with; it leaves no data behind.

## Sharing

mosh-rs shares no data with the publisher or with any third party.

## Downloads and the project site

Installing or updating mosh-rs downloads files from the place you install from, such as GitHub Releases, crates.io or a package manager.
Those services, and the issue tracker on GitHub, have their own privacy policies.

## Changes and contact

Changes to this policy are made in this file, and its history is public in this repository.
Questions go to the [issue tracker](https://github.com/Arunjay4213/mosh-rs/issues).
Security problems go through [SECURITY.md](SECURITY.md).
