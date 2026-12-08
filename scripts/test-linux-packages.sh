#!/usr/bin/env bash
# Install the mosh-rs .deb or .rpm in clean containers and run a real session.
#
# Usage: scripts/test-linux-packages.sh PKG_DIR [IMAGE...]
#   PKG_DIR  holds the packages from scripts/build-linux-packages.sh
#   IMAGE    container images to test (default: ubuntu:24.04 debian:12
#            fedora:latest; for armhf arm32v7/ubuntu:24.04 arm32v7/debian:12
#            and balenalib/raspberry-pi-debian:bookworm, a Raspberry Pi OS
#            (Raspbian) userland built for ARMv6, as Fedora has no 32-bit
#            ARM); images with apt-get get the .deb, images with dnf get the
#            .rpm
#
# Environment:
#   PKGTEST_ARCH         amd64, arm64 or armhf (default: the host's); picks
#                        the packages and the container platform (armhf:
#                        linux/arm/v7, or linux/arm/v6 for the
#                        balenalib/raspberry-pi images, which needs a CPU
#                        that runs 32-bit ARM code or qemu-arm registered
#                        with binfmt_misc)
#   PKGTEST_DOCKER_ARGS  extra `docker run` arguments, e.g. a -v that mounts
#                        a static qemu for running amd64 images on arm64
#
# For each image, in containers on a private docker network:
#   1. install:   the package manager installs the local package file in a
#                 clean container; mosh --version, mosh-server --version,
#                 mosh-client -c, man mosh
#   2. session:   a second container with the package and sshd is the
#                 server; mosh --scrollback logs in over ssh and runs a
#                 command, whose output must reach the client's history
#   3. uninstall: the package manager removes the package; none of its
#                 files may remain
#   4. conflict:  in a fresh container with the distribution's mosh
#                 installed, installing mosh-rs must be refused and leave
#                 mosh installed and working
# Exits 1 if any check fails. Every container and the network are removed
# on exit.
set -euo pipefail

[ $# -ge 1 ] || { sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//' >&2; exit 2; }
pkgdir=$(cd "$1" && pwd)
shift
images=("$@")

arch=${PKGTEST_ARCH:-$(case $(uname -m) in x86_64) echo amd64 ;; aarch64) echo arm64 ;; *) uname -m ;; esac)}
case $arch in
    amd64) platform=linux/amd64 rpm_arch=x86_64 ;;
    arm64) platform=linux/arm64 rpm_arch=aarch64 ;;
    armhf) platform=linux/arm/v7 rpm_arch=none ;;
    *) echo "test-linux-packages: unknown PKGTEST_ARCH $arch" >&2; exit 2 ;;
esac
# The armhf defaults name the arm32v7 repositories, so pulling them never
# retags a host-architecture ubuntu:24.04 or debian:12 on a shared machine.
if [ ${#images[@]} -eq 0 ]; then
    if [ "$arch" = armhf ]; then
        images=(arm32v7/ubuntu:24.04 arm32v7/debian:12 balenalib/raspberry-pi-debian:bookworm)
    else
        images=(ubuntu:24.04 debian:12 fedora:latest)
    fi
fi
read -r -a extra <<< "${PKGTEST_DOCKER_ARGS:-}"

deb=$(cd "$pkgdir" && compgen -G "mosh-rs_*_$arch.deb" | head -1) || true
rpm=$(cd "$pkgdir" && compgen -G "mosh-rs-*.$rpm_arch.rpm" | head -1) || true

prefix=moshrs-pkgtest-$$
net=$prefix-net
containers=()
cleanup() {
    if [ ${#containers[@]} -gt 0 ]; then docker rm -f "${containers[@]}" >/dev/null 2>&1 || true; fi
    docker network rm "$net" >/dev/null 2>&1 || true
}
trap cleanup EXIT
docker network create "$net" >/dev/null

failures=()
fail() { echo "FAIL [$image] $*"; failures+=("[$image] $*"); }

start() { # start NAME: a container from $image that stays up
    containers+=("$1")
    docker run -d --name "$1" --hostname "$1" --network "$net" --platform "$platform" \
        -v "$pkgdir:/pkg:ro" "${extra[@]}" "$image" sleep infinity >/dev/null
}
run() { docker exec "$@"; }
# retry CONTAINER REFRESH COMMAND...: run COMMAND quietly, up to three times,
# running REFRESH in the container between tries. Mirrors sometimes serve
# metadata that fails its checksum for a minute (Fedora, 2026-12-08).
retry() {
    local c=$1 refresh=$2 i
    shift 2
    for i in 1 2 3; do
        quiet "$@" && return 0
        [ $i = 3 ] && break
        echo "retrying after a failed install ($i of 3)"
        run "$c" sh -c "$refresh" > /dev/null 2>&1 || true
        sleep 10
    done
    return 1
}
# Run a command and show its output only if it fails.
quiet() {
    local log
    if ! log=$("$@" 2>&1); then
        echo "$log"
        echo "failed: $*"
        return 1
    fi
}

# The package manager commands for the image in container $1.
detect() {
    if run "$1" sh -c 'command -v apt-get' >/dev/null; then
        kind=deb pkg=$deb
        # The Debian, Ubuntu and balenalib container images leave out man
        # pages and docs (dpkg path-exclude, in a file whose name differs
        # between them), and Ubuntu's diverts /usr/bin/man to a stub that
        # says so; a normal install has them (Ubuntu's unminimize).
        run "$1" sh -c 'grep -l "^path-exclude" /etc/dpkg/dpkg.cfg.d/* | xargs -r rm -f
            if dpkg-divert --list /usr/bin/man | grep -q .; then
                rm -f /usr/bin/man && dpkg-divert --quiet --remove --rename /usr/bin/man
            fi'
        # The balenalib images make apt answer yes to every prompt and skip
        # recommended packages; a normal install asks and installs them.
        run "$1" sh -c 'printf "APT::Get::Assume-Yes \"false\";\nAPT::Install-Recommends \"true\";\n" > /etc/apt/apt.conf.d/99pkgtest'
        run "$1" sh -c 'apt-get update -qq'
        install_local() { run -e DEBIAN_FRONTEND=noninteractive "$1" apt-get install -y -qq "/pkg/$pkg"; }
        install_deps() { local c=$1; shift; retry "$c" 'apt-get update -qq' run -e DEBIAN_FRONTEND=noninteractive "$c" apt-get install -y -qq "$@"; }
        remove_pkg() { run -e DEBIAN_FRONTEND=noninteractive "$1" apt-get purge -y -qq mosh-rs; }
        list_files() { run "$1" dpkg -L mosh-rs; }
        # shellcheck disable=SC2016 # ${Status} is a dpkg-query field, not a shell variable
        is_installed() { [ "$(run "$1" dpkg-query -W -f '${Status}' "$2" 2>/dev/null)" = "install ok installed" ]; }
        sshd_pkgs=(openssh-server) client_pkgs=(tmux man-db)
    elif run "$1" sh -c 'command -v dnf' >/dev/null; then
        kind=rpm pkg=$rpm
        # The Fedora container image sets tsflags=nodocs; a normal install has docs.
        run "$1" sh -c 'sed -i "/^tsflags=nodocs/d" /etc/dnf/dnf.conf'
        install_local() { run "$1" dnf install -y -q "/pkg/$pkg"; }
        install_deps() { local c=$1; shift; retry "$c" 'dnf clean metadata' run "$c" dnf install -y -q "$@"; }
        remove_pkg() { run "$1" dnf remove -y -q mosh-rs; }
        list_files() { run "$1" rpm -ql mosh-rs; }
        is_installed() { run "$1" rpm -q "$2" >/dev/null 2>&1; }
        sshd_pkgs=(openssh-server shadow-utils) client_pkgs=(tmux man-db util-linux)
    else
        echo "no apt-get or dnf in $image" >&2
        exit 1
    fi
    [ -n "$pkg" ] || { echo "no $kind package for $arch in $pkgdir" >&2; exit 1; }
}

for image in "${images[@]}"; do
    # balenalib's Raspberry Pi images exist only for linux/arm/v6.
    case $arch:$image in armhf:balenalib/raspberry-pi*) platform=linux/arm/v6 ;; armhf:*) platform=linux/arm/v7 ;; esac
    # Container names double as hostnames, which may have 64 characters at
    # most, so the image's repository path is left out of them.
    tag=$(echo "${image##*/}" | tr -c 'a-z0-9\n' '-')
    c=$prefix-$tag-client s=$prefix-$tag-server x=$prefix-$tag-conflict
    echo
    echo "######## $image ($arch)"

    start "$c"
    detect "$c"
    echo "== 1. install $pkg in a clean $image container"
    install_local "$c" | tail -3 || fail "installing $pkg"
    v=$(run "$c" mosh --version 2>&1 || true)
    echo "${v%%$'\n'*}"
    [[ $v == "mosh-rs "* ]] || fail "mosh --version is not mosh-rs"
    run "$c" mosh-server --version | sed -n 1p
    colors=$(run -e TERM=xterm-256color "$c" mosh-client -c)
    echo "mosh-client -c: $colors"
    [ "$colors" = 256 ] || fail "mosh-client -c printed $colors"
    install_deps "$c" "${client_pkgs[@]}"
    run -e MANWIDTH=80 "$c" man mosh 2>&1 | sed -n '1,4p;/--scrollback$/,/^$/p' | head -16 || true
    # Read each page whole before searching it: with `man | grep -q` and
    # pipefail, grep's early exit can kill man with SIGPIPE.
    page=$(run -e MANWIDTH=80 "$c" man mosh 2>/dev/null || true)
    grep -q 'mosh-rs/issues' <<< "$page" || fail "man mosh is not the mosh-rs page"
    page=$(run -e MANWIDTH=80 "$c" man mosh-server 2>/dev/null || true)
    grep -q -- '--scrollback MIB' <<< "$page" || fail "man mosh-server lacks --scrollback"
    run "$c" man -w mosh-client
    run "$c" bash -c '. /usr/share/bash-completion/completions/mosh && complete -p mosh' || fail "no bash completion for mosh"

    echo "== 2. session: mosh --scrollback from $c to $s (sshd and the package installed)"
    start "$s"
    detect "$s"
    quiet install_local "$s" || fail "installing $pkg on the server"
    install_deps "$s" "${sshd_pkgs[@]}"
    run "$s" sh -c 'ssh-keygen -A >/dev/null && mkdir -p /run/sshd && useradd -m -s /bin/sh tester && usermod -p "*" tester && /usr/sbin/sshd'
    run "$c" sh -c 'mkdir -p /root/.ssh && ssh-keygen -q -t ed25519 -N "" -f /root/.ssh/id_ed25519'
    run "$c" cat /root/.ssh/id_ed25519.pub |
        run -i "$s" sh -c 'mkdir -p ~tester/.ssh && cat > ~tester/.ssh/authorized_keys && chown -R tester ~tester/.ssh && chmod 700 ~tester/.ssh'
    ssh_opts=(-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR)
    ssh_cmd="ssh ${ssh_opts[*]}"
    # shellcheck disable=SC2016 # expanded by the remote shell
    run "$c" ssh "${ssh_opts[@]}" tester@"$s" 'echo "ssh ok: $(id -un)@$(uname -n), remote mosh-server: $(mosh-server --version | head -1)"'
    # The remote command prints a marker and the server's version; with
    # --scrollback it lands in tmux's history once the session ends.
    # shellcheck disable=SC2016 # expanded by the remote shell
    remote='echo SESSION-MARKER $(uname -m) $(mosh-server --version | head -1); sleep 2'
    run "$c" tmux new-session -d -s t -x 100 -y 30 \
        "env TERM=xterm-256color LANG=C.UTF-8 mosh --scrollback --ssh='$ssh_cmd' tester@$s -- sh -c '$remote'; echo MOSH_EXIT=\$? > /tmp/mosh-exit; sleep 600"
    for _ in $(seq 1 90); do
        run "$c" test -f /tmp/mosh-exit && break
        sleep 1
    done
    pane=$(run "$c" tmux capture-pane -p -S -200 -t t || true)
    echo "-- client pane and history after the session:"
    echo "$pane" | grep -v '^[[:space:]]*$' || true
    rc=$(run "$c" cat /tmp/mosh-exit 2>/dev/null || echo "MOSH_EXIT=none (timed out)")
    echo "$rc"
    [ "$rc" = MOSH_EXIT=0 ] || fail "mosh session: $rc"
    grep -q "SESSION-MARKER .*mosh-server (mosh-rs" <<< "$pane" ||
        fail "the remote command's output did not reach the client"
    docker rm -f "$s" >/dev/null

    echo "== 3. uninstall from $c"
    files=$(list_files "$c" | grep -v '^/\.$')
    remove_pkg "$c" | tail -2 || fail "removing mosh-rs"
    is_installed "$c" mosh-rs && fail "mosh-rs is still installed"
    # Every path that belongs to mosh-rs alone has "mosh" in it; the rest
    # (/usr/bin, /usr/share/man/man1, ...) are shared directories.
    left=$(for f in $files; do case $f in *mosh*) run "$c" test -e "$f" && echo "$f" ;; esac; done || true)
    if [ -n "$left" ]; then fail "left after removal: $left"; else echo "removed; none of the package's $(echo "$files" | wc -w) paths is left"; fi
    run "$c" sh -c 'command -v mosh || command -v mosh-client || command -v mosh-server' && fail "a mosh program is still on PATH"
    docker rm -f "$c" >/dev/null

    echo "== 4. conflict: install mosh-rs where the distribution's mosh is installed"
    start "$x"
    detect "$x"
    install_deps "$x" mosh
    run "$x" mosh --version 2>&1 | sed -n 1p
    if [ "$kind" = deb ]; then
        echo "-- apt-get install /pkg/$pkg (no -y; the prompt gets no answer)"
        run -e DEBIAN_FRONTEND=noninteractive "$x" apt-get install "/pkg/$pkg" < /dev/null 2>&1 | grep -v '^\(Reading\|Building\)' && fail "apt-get installed mosh-rs without asking"
        echo "-- dpkg -i /pkg/$pkg"
        run "$x" dpkg -i "/pkg/$pkg" 2>&1 && fail "dpkg installed mosh-rs over mosh"
        audit=$(run "$x" dpkg --audit 2>&1)
        echo "dpkg --audit: ${audit:-(nothing to report)}"
        [ -z "$audit" ] || fail "dpkg --audit reports a problem"
    else
        echo "-- dnf install -y /pkg/$pkg"
        run "$x" dnf install -y "/pkg/$pkg" 2>&1 && fail "dnf installed mosh-rs over mosh"
    fi
    is_installed "$x" mosh || fail "the distribution's mosh is no longer installed"
    is_installed "$x" mosh-rs && fail "mosh-rs got installed next to mosh"
    v=$(run "$x" mosh --version 2>&1 | sed -n 1p)
    echo "after: mosh --version: $v"
    case $v in mosh-rs*) fail "mosh is now mosh-rs" ;; mosh*) ;; *) fail "mosh no longer runs" ;; esac
    docker rm -f "$x" >/dev/null
done

echo
if [ ${#failures[@]} -gt 0 ]; then
    printf '%s\n' "${#failures[@]} FAILED:" "${failures[@]}"
    exit 1
fi
echo "all checks passed: ${images[*]} ($arch)"
