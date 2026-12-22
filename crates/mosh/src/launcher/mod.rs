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
// Ported from: upstream/scripts/mosh.pl

//! The `mosh` launcher, ported from upstream `scripts/mosh.pl`.
//!
//! Like mosh.pl, the launcher runs ssh with itself as the ProxyCommand
//! (`mosh --fake-proxy -- %h %p`). The proxy resolves the host ssh would have
//! connected to, opens the TCP connection to the first address that accepts
//! it, reports that address as `MOSH IP` on stderr and relays the ssh session
//! over it. So mosh-server sees that address in SSH_CONNECTION, binds it, and
//! the client is started with the same address: both always agree, also on
//! hosts with IPv4 and IPv6 addresses.

use mosh_platform::{errln, errp, outp};
mod relay;

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::process::{exit, Command, Stdio};

use mosh_platform::locale::LOCALE_VARS;
use mosh_platform::netdb;
use mosh_platform::process;

mod bootstrap;
mod sessions;

/// Perl `die` exits with `$!` when it is set, else 255. Before ssh runs that
/// is 255 in practice (checked against /usr/bin/mosh: bad -p gives 255).
const DIE: i32 = 255;
/// After `close $pipe; waitpid $pid, 0` the child is already reaped, so
/// waitpid fails with ECHILD and `$!` is 10. Real mosh 1.4.0 exits with 10
/// for "Did not find mosh server startup message".
const DIE_AFTER_WAIT: i32 = 10;
/// Inside the `while ( <$pipe> )` loop Perl's `$!` is ESPIPE (29), left by
/// its read buffering on the pipe; real mosh exits with 29 for "Bad MOSH
/// CONNECT string" and the other dies in that loop.
const DIE_IN_READ_LOOP: i32 = 29;

fn die(msg: &str, code: i32) -> ! {
    let _ = std::io::stdout().flush();
    errp!("{msg}");
    exit(code)
}

fn usage(argv0: &str) -> String {
    format!(
        r#"Usage: {argv0} [options] [--] [user@]host [command...]
        --client=PATH        mosh client on local machine
                                (default: "mosh-client")
        --server=COMMAND     mosh server on remote machine
                                (default: "mosh-server")

        --predict=adaptive      local echo for slower links [default]
-a      --predict=always        use local echo even on fast links
-n      --predict=never         never use local echo
        --predict=experimental  aggressively echo even when incorrect

-o      --predict-overwrite     prediction overwrites instead of inserting

-4      --family=inet        use IPv4 only
-6      --family=inet6       use IPv6 only
        --family=auto        autodetect network type for single-family hosts only
        --family=all         try all network types
        --family=prefer-inet use all network types, but try IPv4 first [default]
        --family=prefer-inet6 use all network types, but try IPv6 first
-p PORT[:PORT2]
        --port=PORT[:PORT2]  server-side UDP port or range
                                (No effect on server-side SSH port)
        --bind-server={{ssh|any}}  ask the server to reply from an IP address
                                       (default: "ssh")

        --ssh=COMMAND        ssh command to run when setting up session
                                (example: "ssh -p 2222")
                                (default: "ssh")

        --no-ssh-pty         do not allocate a pseudo tty on ssh connection

        --no-init            do not send terminal initialization string

        --scrollback         keep the session's output in this terminal's
                                scrollback (needs a mosh-rs server)

        --ls                 list your sessions on the host
        --attach             go on with a session that is running on the host,
                                instead of starting one: the one you typed
                                into last, or "mosh --attach host SESSION"
        --kill               end a session: "mosh --kill host SESSION"
                                (these three need a mosh-rs server)

        --notify=MODE        how this terminal shows the notifications that
                                remote programs send: auto, off, bell, osc9,
                                osc777 or osc99 (default: auto)
        --notify-command=PROGRAM  local program to run for each notification
                                and bell
        --keyboard=off       do not use this terminal's extended keyboard
                                modes (Shift+Enter and the like)

        --install-server     if the host has no mosh-server, install mosh-rs's
                                for your user there without asking

        --relay=auto         run over ssh when the network blocks UDP [default]
        --relay=always       run over ssh, without UDP
        --relay=never        use UDP only
        --relay-server=COMMAND  mosh-rs server on remote machine that carries
                                the session over ssh (default: --server's)

        --local              run mosh-server locally without using ssh

        --experimental-remote-ip=(local|remote|proxy)  select the method for
                             discovering the remote IP address to use for mosh
                             (default: "proxy")

        --help               this message
        --version            version and copyright information

Please report bugs to https://github.com/Arunjay4213/mosh-rs/issues.
Mosh home page: https://mosh.org
"#
    )
}

fn version_message() -> String {
    let v = env!("CARGO_PKG_VERSION");
    let build = crate::BUILD_VERSION;
    format!(
        "mosh-rs {v} [build {build}]
Copyright 2012 Keith Winstein <mosh-devel@mit.edu>
License GPLv3+: GNU GPL version 3 or later <http://gnu.org/licenses/gpl.html>.
This is free software: you are free to change and redistribute it.
There is NO WARRANTY, to the extent permitted by law.
"
    )
}

fn predict_check(argv0: &str, predict: &str, env_set: bool) {
    if !["adaptive", "always", "never", "experimental"].contains(&predict) {
        let explanation = if env_set {
            " (MOSH_PREDICTION_DISPLAY in environment)"
        } else {
            ""
        };
        errp!("{argv0}: Unknown mode \"{predict}\"{explanation}.\n\n");
        die(&usage(argv0), DIE);
    }
}

/// Text::ParseWords::shellwords: split on whitespace, honoring single
/// quotes, double quotes and backslash escapes.
pub(crate) fn shellwords(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    word.push(c);
                }
            }
            '"' => {
                in_word = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => word.extend(chars.next()),
                        _ => word.push(c),
                    }
                }
            }
            '\\' => {
                in_word = true;
                word.extend(chars.next());
            }
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    words
}

/// `sub shell_quote { join ' ', map {(my $a = $_) =~ s/'/'\\''/g; "'$a'"} @_ }`
/// Whether the user's ssh already holds a ControlMaster connection to
/// `userhost`: `ssh -O check` exits 0 and reports `Master running` on stderr
/// only then (mosh-rs only, PLAN 9.18). Anything else (no ControlPath
/// configured, no socket, an ssh wrapper that does not know `-O` or answers
/// everything with 0, Windows OpenSSH) means "no", and the real ssh run
/// reports real errors later.
fn ssh_control_master_running(ssh: &[String], userhost: &str) -> bool {
    Command::new(&ssh[0])
        .args(&ssh[1..])
        .args(["-O", "check"])
        .arg(userhost)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .is_ok_and(|o| {
            o.status.success() && String::from_utf8_lossy(&o.stderr).contains("Master running")
        })
}

fn shell_quote(args: &[String]) -> String {
    args.iter()
        .map(|a| format!("'{}'", a.replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn locale_vars() -> Vec<String> {
    LOCALE_VARS
        .iter()
        .filter_map(|name| {
            std::env::var_os(name).map(|v| format!("{name}={}", v.to_string_lossy()))
        })
        .collect()
}

/// The checks of mosh.pl lines 213-234 on `PORT[:PORT2]`.
fn check_port_request(argv0: &str, port_request: &str) {
    let (low, high) = match port_request.split_once(':') {
        Some((low, high)) => (low, Some(high)),
        None => (port_request, None),
    };
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !is_number(low) || !high.is_none_or(is_number) {
        die(
            &format!("{argv0}: Server-side port or range ({port_request}) is not valid.\n"),
            DIE,
        );
    }
    // Perl compares numerically; f64 behaves like Perl for over-long digit strings.
    let low_n: f64 = low.parse().expect("digits only, checked above");
    if !(0.0..=65535.0).contains(&low_n) {
        die(
            &format!(
                "{argv0}: Server-side (low) port ({low}) must be within valid range [0..65535].\n"
            ),
            DIE,
        );
    }
    if let Some(high) = high {
        let high_n: f64 = high.parse().expect("digits only, checked above");
        if high_n <= 0.0 || high_n > 65535.0 {
            die(&format!("{argv0}: Server-side high port ({high}) must be within valid range [1..65535].\n"), DIE);
        }
        if low_n == 0.0 {
            die(
                &format!("{argv0}: Server-side port ranges may not be used with starting port 0 ({port_request}).\n"),
                DIE,
            );
        }
        if low_n > high_n {
            die(&format!("{argv0}: Server-side port range ({port_request}): low port greater than high port.\n"), DIE);
        }
    }
}

/// Perl's text for an OS error (`$!` in string context): the message
/// without Rust's " (os error N)" suffix.
fn perl_errstr(e: &std::io::Error) -> String {
    let e = e.to_string();
    e.split(" (os error").next().unwrap_or(&e).to_string()
}

/// `sub resolvename` (mosh.pl lines 484-538): first the host as a numeric
/// address, else its canonical name (AI_CANONNAME) resolved again, then
/// the family filter or order. A failed lookup dies with Perl's `$!` (the
/// errno the resolver left) as the exit code, as `die` does.
fn resolvename(argv0: &str, host: &str, port: &str, family: &str) -> Vec<SocketAddr> {
    let gai_die = |msg: String, e: &netdb::GaiError| -> ! {
        die(&msg, if e.errno != 0 { e.errno } else { DIE })
    };
    /* If the user selected a specific family, parse it. */
    let af = match family {
        "inet" => Some(netdb::Family::Inet),
        "inet6" => Some(netdb::Family::Inet6),
        _ => None,
    };

    /* First try the address as a numeric. */
    let mut res = match netdb::getaddrinfo(host, port, af, netdb::Flags::NumericHost) {
        Ok(res) => res.addrs,
        Err(_) => {
            /* Get canonical name for this host. */
            let canon =
                netdb::getaddrinfo(host, port, af, netdb::Flags::CanonName).unwrap_or_else(|e| {
                    gai_die(
                        format!(
                            "{argv0}: could not get canonical name for {host}: {}\n",
                            e.message
                        ),
                        &e,
                    )
                });
            /* Then get final resolution of the canonical name. */
            let canonname = canon.canonname.unwrap_or_else(|| host.to_string());
            match netdb::getaddrinfo(&canonname, port, af, netdb::Flags::None) {
                Ok(res) => res.addrs,
                Err(e) => gai_die(
                    format!(
                        "{argv0}: could not resolve canonical name {canonname} for {host}: {}\n",
                        e.message
                    ),
                    &e,
                ),
            }
        }
    };

    let is_family = |a: &SocketAddr, fam: &str| {
        if fam == "inet" {
            a.is_ipv4()
        } else {
            a.is_ipv6()
        }
    };
    if af.is_some() {
        /* If v4 or v6 was specified, reduce the host list. */
        res.retain(|a| is_family(a, family));
    } else if let Some(prefer) = family.strip_prefix("prefer-") {
        /* If prefer-* was specified, reorder the host list to put that family first. */
        if prefer != "inet" && prefer != "inet6" {
            die(
                &format!("{argv0}: Invalid preferred family {family}\n"),
                DIE,
            );
        }
        res.sort_by_key(|a| !is_family(a, prefer));
    } else if family != "all" {
        /* If v4/v6/all were not specified, verify that this host only has one address family available. */
        if res.iter().any(|a| a.is_ipv4()) && res.iter().any(|a| a.is_ipv6()) {
            die(&format!("{argv0}: host has both IPv4 and IPv6 addresses, use --family to specify behavior\n"), DIE);
        }
    }
    res
}

/// `getnameinfo( $ai->{addr}, NI_NUMERICHOST )`: the numeric address, with
/// the scope of a link-local IPv6 address.
fn numeric_host(addr: &SocketAddr) -> String {
    match addr {
        SocketAddr::V6(a) if a.scope_id() != 0 => format!("{}%{}", a.ip(), a.scope_id()),
        a => a.ip().to_string(),
    }
}

/// `sub cat` of mosh.pl: copy until end of file or an error, retrying a
/// read interrupted by a signal (`next if ( $n == -1 && $! == EINTR )`),
/// flushing every chunk so the ssh protocol is never held back.
fn cat(from: &mut impl Read, to: &mut impl Write) {
    let mut buf = [0u8; 4096];
    loop {
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if to.write_all(&buf[..n]).is_err() || to.flush().is_err() {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

/// `--fake-proxy -- HOST PORT` (mosh.pl lines 259-311): ssh runs this as its
/// ProxyCommand. Connect to the first address of HOST that accepts a TCP
/// connection on PORT, report it on stderr as `MOSH IP <addr>` (stderr goes
/// into the launcher's pipe; stdout is the ssh protocol stream), then act
/// like netcat between stdin/stdout and the socket.
fn fake_proxy(argv0: &str, family: &str, host: &str, port: &str) -> ! {
    let res = resolvename(argv0, host, port, family);

    /* Now try and connect to something. */
    let mut err = String::new();
    let mut addr_string = String::new();
    let mut sock = None;
    for ai in &res {
        addr_string = numeric_host(ai);
        match TcpStream::connect(ai) {
            Ok(s) => {
                errln!("MOSH IP {addr_string}");
                sock = Some(s);
                break;
            }
            Err(e) => err = perl_errstr(&e),
        }
    }
    let Some(sock) = sock else {
        die(
            &format!("{argv0}: Could not connect to {host}, last tried {addr_string}: {err}\n"),
            DIE,
        );
    };

    /* mosh-rs relay (PLAN.md 13.2): a keystroke must not wait for the
    acknowledgement of the last one */
    let _ = sock.set_nodelay(true);

    /* Act like netcat */
    let socket_to_stdout = match sock.try_clone() {
        Ok(mut from) => std::thread::spawn(move || {
            cat(&mut from, &mut std::io::stdout().lock());
            let _ = from.shutdown(Shutdown::Read);
        }),
        Err(e) => die(&format!("{argv0}: fork: {}\n", perl_errstr(&e)), DIE),
    };
    process::ignore_sighup();
    let mut to = &sock;
    cat(&mut std::io::stdin().lock(), &mut to);
    let _ = sock.shutdown(Shutdown::Write);
    let _ = socket_to_stdout.join();
    exit(0)
}

/// `m{^MOSH CONNECT (\d+?) ([A-Za-z0-9/+]{22})\s*$}`
fn parse_mosh_connect(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("MOSH CONNECT ")?;
    let (port, rest) = rest.split_once(' ')?;
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let key = rest.trim_end();
    let key_ok = key.len() == 22
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'/' || b == b'+');
    key_ok.then(|| (port.to_string(), key.to_string()))
}

/// Whether `s` is a numeric address, for IPv6 also with a zone (`fe80::1%eth0`).
/// The host may have written it, and it goes into the relay's ProxyCommand.
fn is_address(s: &str) -> bool {
    let (address, zone) = s.split_once('%').unwrap_or((s, "0"));
    let zone_char = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    match address.parse() {
        Ok(std::net::IpAddr::V4(_)) => address == s,
        Ok(std::net::IpAddr::V6(_)) => !zone.is_empty() && zone.chars().all(zone_char),
        Err(_) => false,
    }
}

/// `m{^MOSH IP (\S+)\s*$}`
fn parse_mosh_ip(line: &str) -> Option<String> {
    let rest = line.strip_prefix("MOSH IP ")?;
    let ip = rest.trim_end();
    (!ip.is_empty() && !ip.contains(char::is_whitespace)).then(|| ip.to_string())
}

fn os(v: OsString) -> String {
    v.to_string_lossy().into_owned()
}

/// How a mosh.pl option takes its value (the GetOptions spec suffix).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spec {
    /// No suffix: a flag.
    Flag,
    /// `!`: a flag that also accepts `--noNAME` and `--no-NAME`.
    Negatable,
    /// `=s`: a mandatory string value.
    Value,
}

/// mosh.pl lines 155-174 in order (names and aliases, lowercase), plus
/// the mosh-rs only `--scrollback` (PLAN section 6), `--ls`, `--attach` and
/// `--kill` (PLAN 13.1), `--notify`, `--notify-command` and `--keyboard`
/// (PLAN 13.3), `--install-server` (PLAN 13.4), and `--relay` and
/// `--relay-server` (PLAN 13.2).
const OPTIONS: &[(&[&str], Spec)] = &[
    (&["client"], Spec::Value),
    (&["server"], Spec::Value),
    (&["predict"], Spec::Value),
    (&["predict-overwrite", "o"], Spec::Negatable),
    (&["port"], Spec::Value),
    (&["a"], Spec::Flag),
    (&["n"], Spec::Flag),
    (&["family"], Spec::Value),
    (&["4"], Spec::Flag),
    (&["6"], Spec::Flag),
    (&["p"], Spec::Value),
    (&["ssh"], Spec::Value),
    (&["ssh-pty"], Spec::Negatable),
    (&["init"], Spec::Negatable),
    (&["local"], Spec::Flag),
    (&["help"], Spec::Flag),
    (&["version"], Spec::Flag),
    (&["fake-proxy"], Spec::Negatable),
    (&["bind-server"], Spec::Value),
    (&["experimental-remote-ip"], Spec::Value),
    (&["scrollback"], Spec::Flag),
    (&["ls"], Spec::Flag),
    (&["attach"], Spec::Flag),
    (&["kill"], Spec::Flag),
    (&["notify"], Spec::Value),
    (&["notify-command"], Spec::Value),
    (&["keyboard"], Spec::Value),
    (&["install-server"], Spec::Flag),
    (&["relay"], Spec::Value),
    (&["relay-server"], Spec::Value),
];

/// One option from the command line: the first name of its spec, whether
/// it was given as `--noNAME`/`--no-NAME`, and its value (empty for flags).
struct Opt {
    name: &'static str,
    negated: bool,
    value: String,
}

/// `GetOptions` with mosh.pl's configuration, which is Getopt::Long's
/// default: options and arguments may be mixed (permute) until `--`; `-x`
/// and `--x` are the same; long names match case-insensitively and by any
/// unique prefix; no bundling, so `-an` is the option `an`; a mandatory
/// value is `--name=value` or the next argument, whatever it looks like.
/// Prints Getopt::Long's warnings and returns None if any option failed.
fn get_options(args: &[String]) -> Option<(Vec<Opt>, Vec<String>)> {
    let mut table: Vec<(String, usize, bool)> = Vec::new();
    for (i, (names, spec)) in OPTIONS.iter().enumerate() {
        for name in names.iter() {
            table.push((name.to_string(), i, false));
        }
        if *spec == Spec::Negatable {
            for name in names.iter() {
                table.push((format!("no{name}"), i, true));
                table.push((format!("no-{name}"), i, true));
            }
        }
    }

    let mut ok = true;
    let mut opts = Vec::new();
    let mut positional = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--" {
            positional.extend(it.by_ref().cloned());
            break;
        }
        let body = match arg.strip_prefix("--").or_else(|| arg.strip_prefix('-')) {
            Some(body) if arg != "-" => body,
            _ => {
                positional.push(arg.clone());
                continue;
            }
        };
        let (name, inline) = match body.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (body, None),
        };
        let lname = name.to_lowercase();
        if lname.is_empty() {
            errln!("Unknown option: {}", body.to_lowercase());
            ok = false;
            continue;
        }
        let hit = match table.iter().find(|e| e.0 == lname) {
            Some(hit) => hit,
            None => {
                let hits: Vec<&(String, usize, bool)> =
                    table.iter().filter(|e| e.0.starts_with(&lname)).collect();
                let Some(&first) = hits.first() else {
                    errln!("Unknown option: {lname}");
                    ok = false;
                    continue;
                };
                if hits.iter().any(|h| (h.1, h.2) != (first.1, first.2)) {
                    let mut names: Vec<&str> = hits.iter().map(|h| h.0.as_str()).collect();
                    names.sort_unstable();
                    errln!("Option {lname} is ambiguous ({})", names.join(", "));
                    ok = false;
                    continue;
                }
                first
            }
        };
        let (names, spec) = OPTIONS[hit.1];
        let value = if spec == Spec::Value {
            match inline {
                Some(v) if !v.is_empty() => v.to_string(),
                Some(_) => {
                    errln!("Option {} requires an argument", hit.0);
                    ok = false;
                    continue;
                }
                None => match it.next() {
                    Some(v) => v.clone(),
                    None => {
                        errln!("Option {} requires an argument", hit.0);
                        ok = false;
                        continue;
                    }
                },
            }
        } else {
            if inline.is_some() {
                errln!("Option {} does not take an argument", hit.0);
                ok = false;
                continue;
            }
            String::new()
        };
        opts.push(Opt {
            name: names[0],
            negated: hit.2,
            value,
        });
    }
    ok.then_some((opts, positional))
}

/// How the launcher logs in to the host: the options `log_in` needs.
struct Ssh<'a> {
    argv0: &'a str,
    command: &'a [String],
    pty: bool,
    userhost: &'a str,
    family: &'a str,
    use_remote_ip: &'a str,
    localhost: bool,
    port_request: Option<&'a str>,
    /// Keep the connection open for a relay (PLAN 13.2).
    keep_open: bool,
}

/// What one ssh login gave.
struct Login {
    /// `MOSH IP`, or the address that was known before.
    ip: Option<String>,
    /// The server's address in its `SSH_CONNECTION`.
    sship: Option<String>,
    startup: Startup,
    /// With the default address discovery: the quoted ProxyCommand, and the
    /// control socket if the connection is kept open. The relay needs both.
    proxy: Option<(String, Option<String>)>,
}

/// What one ssh login ended with.
enum Startup {
    /// `MOSH CONNECT PORT KEY`.
    Connected { port: String, key: String },
    /// The default server command found no `mosh-server` (PLAN 13.4).
    NoServer(bootstrap::Host),
    /// ssh ended without any of those lines.
    Failed(Failure),
}

/// What the output says about a login without a server.
enum Failure {
    /// Nothing the launcher knows.
    Unknown,
    /// The server does not take a port range.
    BadUdpPort,
    /// The server printed its usage: it does not know the command.
    Usage,
}

/// The remote command that runs `mosh-server ARGS`: the user's `--server`,
/// or the first one found on the host (PLAN 13.4).
fn server_command(server: Option<&str>, localhost: bool, args: &[String]) -> String {
    match server {
        Some(server) => format!("{server} {}", shell_quote(args)),
        None if localhost => format!("mosh-server {}", shell_quote(args)),
        None => bootstrap::find_server_command(args),
    }
}

/// One ssh login (or the local shell with `--local`) that runs
/// `server_command`: the addresses it reported and how it ended. `ip` is the
/// address when it is already known. With `input`, the command gets it on
/// stdin, without a terminal in between.
fn log_in(s: &Ssh, server_command: &str, mut ip: Option<String>, input: Option<Vec<u8>>) -> Login {
    /* Lines the child prints before anything ssh prints. */
    let mut first_lines: Vec<Vec<u8>> = Vec::new();
    let mut proxy: Option<(String, Option<String>)> = None;
    let mut proxy_report: Option<relay::ProxyReport> = None;
    let mut cmd;
    if s.localhost {
        cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(server_command)
            .env_remove("SSH_CONNECTION");
        if let Some(home) = std::env::var_os("HOME") {
            cmd.current_dir(home); /* chdir; # $HOME */
        }
        /* print "MOSH IP ${userhost}\n" */
        first_lines.push(format!("MOSH IP {}", s.userhost).into_bytes());
    } else {
        cmd = Command::new(&s.command[0]);
        cmd.args(&s.command[1..]);
        if input.is_some() {
            cmd.args(["-C", "-T"]);
        } else {
            cmd.arg("-n");
            if s.pty {
                cmd.arg("-tt");
            }
        }
        let mut ssh_connection = String::new();
        if s.use_remote_ip == "remote" {
            /* Ask the server for its IP.  The user's shell may not be
            Posix-compatible so invoke sh explicitly. */
            ssh_connection = format!(
                "sh -c {} ; ",
                shell_quote(&[
                    r#"[ -n "$SSH_CONNECTION" ] && printf "\nMOSH SSH_CONNECTION %s\n" "$SSH_CONNECTION""#
                        .to_string()
                ])
            );
            /* Only with 'remote', we may need to tell SSH which protocol to use. */
            if s.family == "inet" {
                cmd.arg("-4");
            } else if s.family == "inet6" {
                cmd.arg("-6");
            }
        }
        if s.use_remote_ip == "proxy" {
            // mosh-rs only (PLAN 9.18): `-S none` below bypasses an open ssh
            // ControlMaster socket, so say how to use it instead.
            if input.is_none() && ssh_control_master_running(s.command, s.userhost) {
                errp!("{}: ssh has a ControlMaster socket for {}, but the default address discovery opens a new connection (ssh -S none); use --experimental-remote-ip=remote to reuse the socket.\n", s.argv0, s.userhost);
            }
            /* Non-standard shells and broken shrc files cause the ssh
            proxy to break mysteriously. */
            // mosh.pl sets `/bin/sh`; Android has none (PLAN 9.20).
            cmd.env("SHELL", mosh_platform::process::path_bshell());
            let me = std::env::current_exe()
                .map_or(s.argv0.to_string(), |p| p.to_string_lossy().into_owned());
            // `shell_quote( $0, "--family=$family" )`, but quoted for how this
            // system's ssh runs the ProxyCommand (no shell on Windows).
            let quoted_proxy_command = [me, format!("--family={}", s.family)]
                .iter()
                .map(|a| process::proxy_command_quote(a))
                .collect::<Vec<_>>()
                .join(" ");
            /* mosh-rs relay: keep this connection open for a moment */
            let control = s.keep_open.then(relay::control_socket).flatten();
            proxy_report = control
                .as_ref()
                .and_then(|c| relay::ProxyReport::new(c).ok());
            let control = control.filter(|_| proxy_report.is_some());
            let report = proxy_report
                .as_ref()
                .map_or_else(String::new, relay::ProxyReport::proxy_arguments);
            cmd.args(["-S", control.as_deref().unwrap_or("none"), "-o"])
                .arg(format!(
                    "ProxyCommand={quoted_proxy_command} --fake-proxy -- %h %p{report}"
                ));
            if control.is_some() {
                cmd.args(relay::keep_open_options());
            }
            proxy = Some((quoted_proxy_command, control));
        }
        cmd.arg(s.userhost)
            .arg("--")
            .arg(format!("{ssh_connection}{server_command}"));
    }

    let mut sship: Option<String> = None;
    let mut startup = Startup::Failed(Failure::Unknown);
    let mut child = match process::spawn_merged(&mut cmd, input) {
        Ok(child) => Some(child),
        Err(e) => {
            // The forked Perl child warns (`use warnings`) and dies into the
            // pipe. With --local Perl execs through /bin/sh, which exists.
            let what = if s.localhost { "sh" } else { "ssh" };
            if !s.localhost {
                first_lines.push(
                    format!("Can't exec \"{}\": {}", s.command[0], perl_errstr(&e)).into_bytes(),
                );
            }
            first_lines.push(format!("Cannot exec {what}: {}", perl_errstr(&e)).into_bytes());
            None
        }
    };
    let mut lines = std::collections::VecDeque::from(first_lines);
    let stdout = std::io::stdout();
    loop {
        if lines.is_empty() {
            let line = child.as_mut().and_then(|c| c.read_line().ok().flatten());
            /* mosh-rs relay: what the ProxyCommand wrote before that */
            lines.extend(proxy_report.iter_mut().flat_map(|r| r.new_lines()));
            lines.extend(line);
        }
        let Some(raw) = lines.pop_front() else { break };
        let line = String::from_utf8_lossy(&raw);
        if line.starts_with("MOSH IP ") {
            if ip.is_some() {
                die(
                    &format!("{} error: detected attempt to redefine MOSH IP.\n", s.argv0),
                    DIE_IN_READ_LOOP,
                );
            }
            /* with --local it is what the user typed as the host */
            let usable = |ip: &String| s.localhost || is_address(ip);
            ip = Some(parse_mosh_ip(&line).filter(usable).unwrap_or_else(|| {
                die(&format!("Bad MOSH IP string: {line}\n"), DIE_IN_READ_LOOP)
            }));
        } else if line.starts_with("MOSH SSH_CONNECTION ") {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.len() == 6 && is_address(words[4]) {
                sship = Some(words[4].to_string());
            } else {
                die(
                    &format!("Bad MOSH SSH_CONNECTION string: {line}\n"),
                    DIE_IN_READ_LOOP,
                );
            }
        } else if line.starts_with("MOSH CONNECT ") {
            match parse_mosh_connect(&line) {
                Some((port, key)) => {
                    startup = Startup::Connected { port, key };
                    break;
                }
                None => die(
                    &format!("Bad MOSH CONNECT string: {line}\n"),
                    DIE_IN_READ_LOOP,
                ),
            }
        } else if let Some(host) = bootstrap::Host::parse(&line) {
            startup = Startup::NoServer(host);
        } else {
            if s.port_request.is_some_and(|p| p.contains(':')) && line.contains("Bad UDP port") {
                startup = Startup::Failed(Failure::BadUdpPort);
            } else if line.starts_with("Usage: ")
                && matches!(startup, Startup::Failed(Failure::Unknown))
            {
                startup = Startup::Failed(Failure::Usage);
            }
            let mut out = stdout.lock();
            let _ = out.write_all(&raw);
            let _ = out.write_all(b"\n");
            let _ = out.flush();
        }
    }
    if let Some(child) = child {
        let _ = child.finish();
    }
    Login {
        ip,
        sship,
        startup,
        proxy,
    }
}

/// Run the launcher with the process arguments; never returns.
pub fn main() -> ! {
    let mut args = std::env::args_os();
    let argv0 = args.next().map(os).unwrap_or_else(|| "mosh".to_string());
    let cmdline: Vec<String> = args.map(os).collect();

    let mut client = process::default_client_program();
    let mut server: Option<String> = None;
    let mut predict: Option<String> = None;
    let mut overwrite = false;
    let mut bind_ip: Option<String> = None;
    let mut use_remote_ip = "proxy".to_string();
    let mut family = "prefer-inet".to_string();
    let mut port_request: Option<String> = None;
    let mut ssh = vec!["ssh".to_string()];
    let mut term_init = true;
    let mut localhost = false;
    let mut ssh_pty = true;
    let mut help = false;
    let mut version = false;
    let mut fake_proxy_opt: Option<bool> = None;
    let mut scrollback = false;
    let mut list_sessions = false;
    let mut attach = false;
    let mut kill = false;
    /* mosh-rs (PLAN.md 13.3): variables for the client */
    let mut client_env: Vec<(&str, String)> = Vec::new();
    let mut install_server = false;
    let mut relay_mode: Option<String> = None;
    let mut relay_server: Option<String> = None;

    let Some((opts, mut positional)) = get_options(&cmdline) else {
        die(&usage(&argv0), DIE);
    };
    let mut options = sessions::options_text(&opts);
    for opt in opts {
        match opt.name {
            "client" => client = opt.value,
            "server" => server = Some(opt.value),
            "predict" => predict = Some(opt.value),
            "predict-overwrite" => overwrite = !opt.negated,
            "port" | "p" => port_request = Some(opt.value),
            "a" => predict = Some("always".to_string()),
            "n" => predict = Some("never".to_string()),
            "family" => family = opt.value,
            "4" => family = "inet".to_string(),
            "6" => family = "inet6".to_string(),
            "ssh" => ssh = shellwords(&opt.value),
            "ssh-pty" => ssh_pty = !opt.negated,
            "init" => term_init = !opt.negated,
            "local" => localhost = true,
            "help" => help = true,
            "version" => version = true,
            /* `\my $fake_proxy`: --nofake-proxy also defines it */
            "fake-proxy" => fake_proxy_opt = Some(!opt.negated),
            "bind-server" => bind_ip = Some(opt.value),
            "experimental-remote-ip" => use_remote_ip = opt.value,
            "scrollback" => scrollback = true,
            "ls" => list_sessions = true,
            "attach" => attach = true,
            "kill" => kill = true,
            "notify" => {
                let modes = ["auto", "off", "bell", "osc9", "osc777", "osc99"];
                if !modes.contains(&opt.value.as_str()) {
                    let modes = modes.join(", ");
                    die(&format!("{argv0}: --notify must be one of {modes}\n"), DIE);
                }
                client_env.push(("MOSH_NOTIFY", opt.value));
            }
            "notify-command" => client_env.push(("MOSH_NOTIFY_COMMAND", opt.value)),
            "keyboard" => {
                if !["auto", "off"].contains(&opt.value.as_str()) {
                    die(&format!("{argv0}: --keyboard must be auto or off\n"), DIE);
                }
                client_env.push(("MOSH_KEYBOARD", opt.value));
            }
            "install-server" => install_server = true,
            "relay" => relay_mode = Some(opt.value),
            "relay-server" => relay_server = Some(opt.value),
            other => unreachable!("option {other} is in OPTIONS but not handled"),
        }
    }

    if help {
        outp!("{}", usage(&argv0));
        exit(0);
    }
    if version {
        outp!("{}", version_message());
        exit(0);
    }

    let predict = match predict {
        Some(p) => {
            predict_check(&argv0, &p, false);
            p
        }
        None => match std::env::var("MOSH_PREDICTION_DISPLAY") {
            Ok(p) => {
                predict_check(&argv0, &p, true);
                p
            }
            Err(_) => "adaptive".to_string(),
        },
    };

    /* mosh-rs relay (PLAN.md 13.2): the option, else the environment */
    let relay_env = std::env::var("MOSH_RELAY").ok().filter(|m| !m.is_empty());
    let relay_mode = relay_mode
        .or(relay_env)
        .unwrap_or_else(|| "auto".to_string());
    if !relay::is_mode(&relay_mode) {
        errp!("{argv0}: Unknown relay mode \"{relay_mode}\" (use auto, always or never).\n\n");
        die(&usage(&argv0), DIE);
    }

    if !["local", "remote", "proxy"].contains(&use_remote_ip.as_str()) {
        // mosh.pl line 196; Perl's " at SCRIPT line N." suffix is not copied.
        die(&format!("Unknown parameter {use_remote_ip}\n"), DIE);
    }

    family = family.to_lowercase();
    if overwrite {
        std::env::set_var("MOSH_PREDICTION_OVERWRITE", "yes");
    }

    if let Some(port_request) = &port_request {
        check_port_request(&argv0, port_request);
    }

    std::env::remove_var("MOSH_PREDICTION_DISPLAY");

    if fake_proxy_opt.is_some() {
        let [host, port, ..] = positional.as_slice() else {
            die(&usage(&argv0), DIE);
        };
        /* mosh-rs relay: the report file has no more use for its name, and
        this way none is left when the login is interrupted */
        if let Some(report) = positional.get(2) {
            let _ = std::fs::remove_file(report);
        }
        fake_proxy(&argv0, &family, host, port);
    }

    if positional.is_empty() || ssh.is_empty() {
        die(&usage(&argv0), DIE);
    }
    let mut userhost = positional.remove(0);
    /* mosh-rs: for the client's "Last contact" message */
    let server_name = userhost.rsplit('@').next().unwrap_or("").to_string();
    /* mosh-rs (PLAN.md 13.1): the word after the host is the session, and
    there is no command */
    let most_words = match (list_sessions, attach, kill) {
        (false, false, false) => usize::MAX,
        (true, false, false) => 0,
        (false, true, false) | (false, false, true) => 1,
        _ => die(&usage(&argv0), DIE), /* more than one of them */
    };
    if positional.len() > most_words {
        die(&usage(&argv0), DIE);
    }
    if list_sessions || kill {
        let remote = sessions::Remote {
            ssh: &ssh,
            userhost: &userhost,
            server: server.as_deref(),
            family: &family,
            local: localhost,
        };
        if list_sessions {
            sessions::list(&argv0, &remote);
        }
        let Some(session) = positional.first() else {
            die(
                &format!("{argv0}: --kill needs the number of a session; {argv0} --ls {userhost} shows them.\n"),
                DIE,
            );
        };
        sessions::kill(&argv0, &remote, session);
    }
    let mut server_args = Vec::new();
    if attach {
        server_args.push("attach".to_string());
        server_args.append(&mut positional);
    }
    let command = positional;
    let mut bind_arguments: Vec<String> = Vec::new();
    match bind_ip.as_deref() {
        None => {}
        Some(b) if b.eq_ignore_ascii_case("ssh") => {}
        Some(b) if b.eq_ignore_ascii_case("any") => {}
        // PLAN 9.3: only ssh and any.
        Some(b) => die(
            &format!("{argv0}: --bind-server={b} is not supported (use ssh or any).\n"),
            DIE,
        ),
    }
    if bind_ip
        .as_deref()
        .is_none_or(|b| b.eq_ignore_ascii_case("ssh"))
    {
        if !localhost {
            bind_arguments.push("-s".to_string());
        } else {
            bind_arguments.extend(["-i".to_string(), userhost.clone()]);
        }
    }

    /* Count colors */
    let colors = match Command::new(&client)
        .arg("-c")
        .stderr(Stdio::inherit())
        .output()
    {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
        /* close COLORCOUNT or die: `die` exits with the child's status */
        Ok(out) => die(
            "Died\n",
            out.status.code().filter(|&c| c != 0).unwrap_or(DIE),
        ),
        Err(e) => {
            errln!("Can't exec \"{client}\": {}", perl_errstr(&e));
            die(
                &format!("Can't count colors: {}\n", perl_errstr(&e)),
                e.raw_os_error().filter(|&c| c != 0).unwrap_or(DIE),
            );
        }
    };
    /* chomp removes one newline; `$` in the check also matches before a final newline */
    let colors = colors.strip_suffix('\n').unwrap_or(&colors);
    let digits = colors.strip_suffix('\n').unwrap_or(colors);
    let colors = if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        colors.to_string()
    } else {
        "0".to_string()
    };

    std::env::set_var("MOSH_CLIENT_PID", std::process::id().to_string()); /* We don't support this, but it's useful for test and debug. */

    /* If we are using a locally-resolved address, we have to get it before we fork,
    so both parent and child get it. */
    let mut ip: Option<String> = None;
    if use_remote_ip == "local" {
        /* "parse" the host from what the user gave us */
        let (user, host) = match userhost.rfind('@') {
            Some(at) => userhost.split_at(at + 1),
            None => ("", userhost.as_str()),
        };
        /* get list of addresses */
        let res = resolvename(&argv0, host, "22", &family);
        /* Use only the first address as the Mosh IP */
        let Some(hostaddr) = res.first() else {
            // mosh.pl line 343; Perl's " at SCRIPT line N." suffix is not copied.
            die(&format!("could not find address for {host}\n"), DIE);
        };
        let addr_string = numeric_host(hostaddr);
        userhost = format!("{user}{addr_string}");
        ip = Some(addr_string);
    }

    server_args.extend(["new".to_string(), "-c".to_string(), colors]);
    server_args.extend(bind_arguments);
    if let Some(port_request) = &port_request {
        server_args.extend(["-p".to_string(), port_request.clone()]);
    }
    for l in locale_vars() {
        server_args.extend(["-l".to_string(), l]);
    }
    if !command.is_empty() {
        server_args.push("--".to_string());
        server_args.extend(command);
    }
    let start_command = server_command(server.as_deref(), localhost, &server_args);

    let remote = Ssh {
        argv0: &argv0,
        command: &ssh,
        pty: ssh_pty,
        userhost: &userhost,
        family: &family,
        use_remote_ip: &use_remote_ip,
        localhost,
        port_request: port_request.as_deref(),
        keep_open: relay_mode != "never",
    };
    let known_ip = ip;
    let mut login = log_in(&remote, &start_command, known_ip.clone(), None);
    if let Startup::NoServer(host) = &login.startup {
        if attach {
            /* a server installed now could not know the session */
            let msg = sessions::no_server(&userhost);
            die(&format!("{argv0}: {msg}\n"), DIE_AFTER_WAIT);
        }
        /* mosh-rs only (PLAN 13.4): install it in a second login, which also starts it. */
        let install = bootstrap::prepare(
            &argv0,
            &userhost,
            host,
            install_server,
            &cmdline,
            &server_args,
        )
        .unwrap_or_else(|msg| die(&msg, DIE_AFTER_WAIT));
        login = log_in(&remote, &install.command, known_ip, Some(install.server));
        /* the relay and the way back must not depend on another server that
        somebody puts on the PATH while the session runs */
        let installed = bootstrap::INSTALLED_SERVER;
        options += &format!(" --server={}", sessions::word(installed));
        server = Some(installed.to_string());
    }

    let ip = match (login.ip, login.sship) {
        (Some(ip), _) => ip,
        (None, Some(sship)) => {
            errp!("{argv0}: Using remote IP address {sship} from $SSH_CONNECTION for hostname {userhost}\n");
            sship
        }
        (None, None) => die(
            &format!("{argv0}: Did not find remote IP address (is SSH ProxyCommand disabled?).\n"),
            DIE_AFTER_WAIT,
        ),
    };
    let (port, key) = match login.startup {
        Startup::Connected { port, key } => (port, key),
        Startup::Failed(Failure::BadUdpPort) => die(
            &format!("{argv0}: Server does not support UDP port range option.\n"),
            DIE_AFTER_WAIT,
        ),
        Startup::Failed(Failure::Usage) if attach => {
            die(&format!("{argv0}: {}\n", sessions::TOO_OLD), DIE_AFTER_WAIT)
        }
        _ if attach => die(
            /* the server has said why */
            &format!("{argv0}: Could not attach to a session on {userhost}.\n"),
            DIE_AFTER_WAIT,
        ),
        _ => die(
            &format!("{argv0}: Did not find mosh server startup message. (Have you installed mosh on your server?)\n"),
            DIE_AFTER_WAIT,
        ),
    };

    /* Now start real mosh client */
    let mut client_cmd = Command::new(&client);
    client_cmd
        .arg(format!("-# {} |", cmdline.join(" ")))
        .arg(&ip)
        .arg(&port);
    client_cmd
        .env("MOSH_KEY", key)
        .env("MOSH_PREDICTION_DISPLAY", &predict)
        .env("MOSH_SERVER_NAME", server_name)
        /* mosh-rs (PLAN.md 13.1): shown when the client leaves a session */
        .env(
            "MOSH_ATTACH_COMMAND",
            format!("{argv0}{options} --attach {}", sessions::word(&userhost)),
        );
    /* mosh-rs (PLAN.md 13.1): without a screen, leave the session alone */
    client_cmd.env_remove("MOSH_ATTACHING");
    if attach {
        client_cmd.env("MOSH_ATTACHING", "1");
    }
    if !term_init {
        client_cmd.env("MOSH_NO_TERM_INIT", "1");
    }
    /* mosh-rs scrollback (PLAN.md 6.4): the client asks the server for history */
    if scrollback {
        client_cmd.env("MOSH_SCROLLBACK", "1");
    }
    client_cmd.envs(client_env);
    /* mosh-rs relay (PLAN.md 13.2): how the client can use ssh instead of UDP */
    client_cmd.env_remove("MOSH_RELAY_SSH");
    if relay_mode != "never" && !localhost {
        let reach = match &login.proxy {
            Some((command, control)) => relay::Reach::Proxy {
                command,
                ip: &ip,
                control: control.as_deref(),
            },
            None => relay::Reach::Direct,
        };
        /* the address tells sessions of the user with the same port apart */
        let relay_args = ["relay", "-p", &port, "-i", &ip].map(str::to_string);
        let relay = relay_server.as_deref().or(server.as_deref());
        let relay = server_command(relay, localhost, &relay_args);
        client_cmd.env("MOSH_RELAY", &relay_mode).env(
            "MOSH_RELAY_SSH",
            relay::ssh_commands(&ssh, &reach, &userhost, &relay),
        );
    }
    let err = process::exec(&mut client_cmd);
    die(&format!("{argv0}: Cannot exec {client}: {err}\n"), DIE);
}
