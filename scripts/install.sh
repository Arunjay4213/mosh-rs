#!/bin/sh
# Install mosh-rs (https://github.com/Arunjay4213/mosh-rs) on Linux or macOS
# from the static release archive for this computer, after checking the
# archive against its published SHA-256.
#
#   curl -fsSL https://raw.githubusercontent.com/Arunjay4213/mosh-rs/main/scripts/install.sh | sh
#
# Options (through a pipe: ... | sh -s -- --version v0.1.5): see --help.
# Needs curl or wget, tar, and sha256sum or shasum. POSIX sh (dash, busybox).
set -eu

repo_url=https://github.com/Arunjay4213/mosh-rs
# The release download location; only the tests change it.
releases=${MOSH_RS_RELEASES_URL:-$repo_url/releases}
programs="mosh mosh-client mosh-server"

say() { printf '%s\n' "$*"; }
die() { printf 'mosh-rs install: error: %s\n' "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

usage() {
	cat <<EOF
Install mosh-rs from a GitHub release on Linux or macOS.

Usage: install.sh [--version VERSION] [--uninstall] [--help]
  curl -fsSL https://raw.githubusercontent.com/Arunjay4213/mosh-rs/main/scripts/install.sh | sh
  curl -fsSL .../install.sh | sh -s -- --version v0.1.5

  --version V   install release V, for example v0.1.5 (default: the latest
                release; the MOSH_RS_VERSION environment variable works too)
  --uninstall   remove the mosh-rs programs, man pages and bash completion
                from /usr/local and ~/.local
  --help        show this help

The script installs mosh, mosh-client and mosh-server into /usr/local/bin
(using sudo when needed and available), or else into ~/.local/bin, plus the
man pages and bash completion. It checks the download against the release's
.sha256 file and stops before installing anything if a step fails.
Source and documentation: $repo_url
EOF
}

# fetch URL FILE: download, failing on HTTP errors.
fetch() {
	if have curl; then curl -fsSL -o "$2" "$1"; else wget -q -O "$2" "$1"; fi
}

# Prints the tag of the latest release, taken from the redirect of
# .../releases/latest to .../releases/tag/<tag> (no GitHub API, no jq).
latest_version() {
	if have curl; then
		out=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$releases/latest") || return 1
	else
		out=$(wget -S --spider "$releases/latest" 2>&1) || return 1
	fi
	printf '%s\n' "$out" | sed -n 's|.*/releases/tag/\(v[0-9][^/[:space:]]*\).*|\1|p' | tail -n 1
}

sha256() {
	if have sha256sum; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d ' ' -f 1
}

# Runs a command as root through sudo when the target directory needs it.
as_owner() {
	if [ -n "$sudo" ]; then sudo "$@"; else "$@"; fi
}

# True when PATH (a directory or file) is writable or could be created.
writable() {
	if [ -e "$1" ]; then [ -w "$1" ]; else writable "$(dirname "$1")"; fi
}

# Sets prefix (/usr/local or ~/.local) and sudo ("" or "sudo").
choose_prefix() {
	sudo=
	prefix=/usr/local
	if [ "$(id -u)" = 0 ] || writable /usr/local/bin; then
		return
	fi
	if have sudo; then
		# Through a pipe, sudo asks for the password on the terminal, so it
		# works when there is one or when it needs no password.
		if sudo -n true 2>/dev/null || (: </dev/tty) 2>/dev/null; then
			sudo=sudo
			return
		fi
		say "sudo needs a password and there is no terminal to ask for it."
	fi
	prefix=$HOME/.local
}

# Prints the first non-empty line of a program's --version, or nothing.
version_of() {
	if [ -x "$1" ]; then "$1" --version 2>/dev/null | sed -n '/./{p;q;}'; fi
}

# Prints the directory of a file with symlinks resolved, or nothing.
real_dir() {
	if [ -n "$1" ]; then (cd "$(dirname "$1")" 2>/dev/null && pwd -P); fi
}

detect_target() {
	os=$(uname -s)
	cpu=$(uname -m)
	case $os in
	Linux)
		case $cpu in
		x86_64 | aarch64) target=$cpu-unknown-linux-musl ;;
		arm64) target=aarch64-unknown-linux-musl ;;
		armv7l | armv8l) target=armv7-unknown-linux-musleabihf ;;
		armv6l) target=arm-unknown-linux-musleabihf ;;
		*) die "there is no mosh-rs build for $cpu Linux. Build it from source with cargo: $repo_url#with-cargo" ;;
		esac
		;;
	Darwin)
		# A shell running under Rosetta reports x86_64 on Apple silicon.
		if [ "$cpu" = x86_64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null)" = 1 ]; then
			cpu=arm64
		fi
		case $cpu in
		arm64) target=aarch64-apple-darwin ;;
		x86_64) target=x86_64-apple-darwin ;;
		*) die "there is no mosh-rs build for $cpu macOS." ;;
		esac
		;;
	MINGW* | MSYS* | CYGWIN*) die "this script is for Linux and macOS. On Windows use Scoop or the zip: $repo_url#windows-x86_64-and-arm64" ;;
	*) die "there is no mosh-rs build for $os. Build it from source with cargo: $repo_url#with-cargo" ;;
	esac
}

uninstall() {
	say "mosh-rs uninstall: removing mosh-rs programs, man pages and bash completion from /usr/local and $HOME/.local"
	found=
	for prefix in /usr/local "$HOME/.local"; do
		ours=
		for p in $programs; do
			case $(version_of "$prefix/bin/$p") in
			*mosh-rs*) ours=1 ;;
			esac
		done
		[ -n "$ours" ] || continue
		found=1
		sudo=
		if ! writable "$prefix/bin"; then
			have sudo || die "$prefix/bin is not writable and there is no sudo; run this as root."
			sudo=sudo
		fi
		for f in "$prefix/bin/mosh" "$prefix/bin/mosh-client" "$prefix/bin/mosh-server" \
			"$prefix/share/man/man1/mosh.1" "$prefix/share/man/man1/mosh-client.1" \
			"$prefix/share/man/man1/mosh-server.1" "$prefix/share/bash-completion/completions/mosh"; do
			if [ -e "$f" ]; then
				say "  removing $f${sudo:+ (with sudo)}"
				as_owner rm -f "$f"
			fi
		done
	done
	[ -n "$found" ] || say "No mosh-rs installation found in /usr/local/bin or $HOME/.local/bin."
	if [ -e /usr/bin/mosh ]; then say "/usr/bin/mosh (from a package) was not touched."; fi
	return 0
}

install_mosh_rs() {
	detect_target
	have curl || have wget || die "this script needs curl or wget to download the release."
	have sha256sum || have shasum || die "this script needs sha256sum or shasum to check the download."
	have tar || die "this script needs tar."

	if [ -z "$version" ]; then
		version=$(latest_version) || true
		[ -n "$version" ] || die "could not find the latest release at $releases/latest. Set one with --version, for example --version v0.1.5."
		latest=" (the latest release)"
	fi
	case $version in v*) ;; *) version=v$version ;; esac

	name=mosh-rs-$version-$target
	url=$releases/download/$version/$name.tar.gz
	choose_prefix
	bindir=$prefix/bin
	mandir=$prefix/share/man/man1
	compdir=$prefix/share/bash-completion/completions

	say "mosh-rs install plan:"
	say "  release:  $version${latest:-}"
	say "  download: $url (and its .sha256, to check it)"
	say "  install:  mosh, mosh-client, mosh-server into $bindir${sudo:+ (with sudo)}"
	say "            man pages into $mandir, bash completion into $compdir"
	for p in $programs; do
		v=$(version_of "$bindir/$p")
		if [ -n "$v" ]; then say "  replaces: $bindir/$p ($v)"; fi
	done
	if [ -e /usr/bin/mosh ]; then
		say "  note:     /usr/bin/mosh ($(version_of /usr/bin/mosh), from a package) is left as it is."
		if [ "$prefix" = /usr/local ]; then
			say "            /usr/local/bin comes before /usr/bin on PATH, so 'mosh' runs mosh-rs."
		fi
	fi
	if [ "$os" = Darwin ] && have brew; then
		say "  note:     with Homebrew, 'brew install Arunjay4213/mosh-rs/mosh-rs' installs mosh-rs and keeps it updated."
	fi

	tmp=$(mktemp -d 2>/dev/null || mktemp -d -t mosh-rs)
	trap 'rm -rf "$tmp"' EXIT
	trap 'exit 1' HUP INT TERM

	if ! fetch "$url.sha256" "$tmp/$name.tar.gz.sha256"; then
		if [ "$target" = arm-unknown-linux-musleabihf ]; then
			die "release $version has no build for ARMv6 (armv6l: Raspberry Pi 1, Zero and Zero W). ARMv6 builds start with v0.1.6; install that or a later release with --version, or build from source: $repo_url#with-cargo"
		fi
		die "could not download $url.sha256 (no such release, no $target build in it, or a network problem). Nothing was installed."
	fi
	fetch "$url" "$tmp/$name.tar.gz" || die "could not download $url. Nothing was installed."
	want=$(cut -d ' ' -f 1 <"$tmp/$name.tar.gz.sha256")
	got=$(sha256 "$tmp/$name.tar.gz")
	if [ "${#want}" != 64 ] || [ "$got" != "$want" ]; then
		die "checksum mismatch for $name.tar.gz: expected '$want', got '$got'. The download is damaged or was changed; nothing was installed."
	fi
	say "Checked SHA-256 of $name.tar.gz: $got"
	tar xzf "$tmp/$name.tar.gz" -C "$tmp" || die "could not unpack $name.tar.gz. Nothing was installed."
	src=$tmp/$name
	for p in $programs; do
		[ -f "$src/$p" ] || die "$name.tar.gz has no $p. Nothing was installed."
	done

	as_owner mkdir -p "$bindir" || die "could not create $bindir."
	for p in $programs; do
		# Copy, then rename over the old file, so a running mosh-server
		# (an open session) does not stop the update with "Text file busy".
		if ! { as_owner cp "$src/$p" "$bindir/.$p.new" &&
			as_owner chmod 755 "$bindir/.$p.new" &&
			as_owner mv -f "$bindir/.$p.new" "$bindir/$p"; }; then
			die "could not install $bindir/$p."
		fi
		say "Installed $bindir/$p"
	done
	if [ -d "$src/man" ] && as_owner mkdir -p "$mandir" 2>/dev/null; then
		for f in "$src"/man/*.1; do
			as_owner cp "$f" "$mandir/" && as_owner chmod 644 "$mandir/${f##*/}"
		done
		say "Installed the man pages into $mandir"
	fi
	if [ -f "$src/bash-completion/mosh" ] && as_owner mkdir -p "$compdir" 2>/dev/null; then
		as_owner cp "$src/bash-completion/mosh" "$compdir/mosh" && as_owner chmod 644 "$compdir/mosh"
		say "Installed the bash completion into $compdir/mosh"
	fi

	say "$("$bindir/mosh" --version | head -n 1) is installed."
	# Compare directories with symlinks resolved: on Fedora /usr/local/sbin
	# is a link to /usr/local/bin and comes first on PATH.
	found=$(command -v mosh 2>/dev/null || true)
	if [ "$(real_dir "$found")" != "$(real_dir "$bindir/mosh")" ]; then
		case ":$PATH:" in
		*":$bindir:"*) say "Note: $found comes before $bindir on your PATH, so 'mosh' runs that one. Run $bindir/mosh, or put $bindir first on PATH." ;;
		*) say "Note: $bindir is not on your PATH. Add it, for example with: export PATH=\"$bindir:\$PATH\"" ;;
		esac
	fi
	if [ "$prefix" != /usr/local ]; then
		say "If this computer is a mosh server: mosh-rs 0.2 and later finds mosh-server in $bindir by itself. From another mosh, connect to it with"
		say "  mosh --server=~/.local/bin/mosh-server host"
		say "That is needed for --scrollback, which needs the mosh-rs mosh-server."
	elif [ "$os" = Darwin ]; then
		say "If this Mac is a mosh server: mosh-rs 0.2 and later finds mosh-server in /usr/local/bin by itself. From another mosh, connect to it with"
		say "  mosh --server=/usr/local/bin/mosh-server host"
	fi
	have ssh || say "Note: mosh starts sessions through ssh, which is not installed (openssh-client on Debian and Ubuntu)."
}

main() {
	version=${MOSH_RS_VERSION:-}
	action=install
	while [ $# -gt 0 ]; do
		case $1 in
		--version)
			[ $# -ge 2 ] || die "--version needs a value, for example --version v0.1.5"
			version=$2
			shift
			;;
		--version=*) version=${1#--version=} ;;
		--uninstall) action=uninstall ;;
		-h | --help)
			usage
			exit 0
			;;
		*) die "unknown option $1 (see --help)" ;;
		esac
		shift
	done
	: "${HOME:?HOME is not set}"
	if [ "$action" = uninstall ]; then uninstall; else install_mosh_rs; fi
}

# Everything runs from here, so a download through a pipe that stops early
# runs nothing.
main "$@"
