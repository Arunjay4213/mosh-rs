#!/usr/bin/env bash
# `mosh host` on hosts that have no mosh-server (PLAN.md section 13.4), end to
# end against throwaway Docker containers with sshd.
#
# Usage: tests/install-server.sh [--keep-images]
#
# Builds the servers for Linux arm64, x86_64, ARMv7 and ARMv6, then two static
# clients for this machine: a release client, which holds the servers' SHA-256
# list as the release workflow builds it, and a source client, which does not.
# Serves release archives from a local web server (MOSH_RS_RELEASES_URL) and
# runs every case below through a real terminal (tmux) and real ssh.
# The containers are on a Docker network without internet access.
# Needs docker, tmux, python3, ssh, the four Rust musl targets, and, for the
# stock mosh cases, the real mosh 1.4 in /usr/bin.
# Ports: 62300 (web server), 62301-62399 UDP (inside the containers).
# start sets the ip_ variables by name.
# shellcheck disable=SC2154
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
work=$(mktemp -d /tmp/mosh-rs-install.XXXXXX)
id=mosh-rs-install-$$
web=62300
images=()
containers=()
failures=0

cleanup() {
    [ -z "${web_pid:-}" ] || kill "$web_pid" 2>/dev/null || true
    tmux -S "$work/tmux" kill-server 2>/dev/null || true
    for c in "${containers[@]}"; do docker rm -f "$c" >/dev/null 2>&1 || true; done
    docker network rm "$id" >/dev/null 2>&1 || true
    if [ "${keep_images:-}" != 1 ]; then
        for i in "${images[@]}"; do docker rmi "$i" >/dev/null 2>&1 || true; done
    fi
    rm -rf "$work"
}
trap cleanup EXIT
[ "${1:-}" != --keep-images ] || keep_images=1

ok() { echo "ok    $*"; }
bad() { echo "FAIL  $*"; failures=$((failures + 1)); }

### Builds: servers first, then the clients, as in release.yml.

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
host=$(uname -m)-unknown-linux-musl
targets=(aarch64-unknown-linux-musl x86_64-unknown-linux-musl armv7-unknown-linux-musleabihf arm-unknown-linux-musleabihf)
export CARGO_PROFILE_RELEASE_STRIP=symbols
unset MOSH_RS_SERVER_SHA256
args=()
for t in "${targets[@]}"; do args+=(--target "$t"); done
cargo build -q -j3 --release --locked -p mosh --bin mosh-server "${args[@]}"
for t in "${targets[@]}"; do
    install -D "target/$t/release/mosh-server" "$work/servers/mosh-server-$t/mosh-server"
done
# Not used here, but the list must name them.
for t in aarch64-apple-darwin x86_64-apple-darwin; do
    mkdir -p "$work/servers/mosh-server-$t"
    echo "placeholder for $t" >"$work/servers/mosh-server-$t/mosh-server"
done
client() { # NAME: build the clients for this machine into $work/NAME
    cargo build -q -j3 --release --locked --target "$host" -p mosh --bin mosh --bin mosh-client
    mkdir "$work/$1"
    cp "target/$host/release/mosh" "target/$host/release/mosh-client" "$work/$1/"
}
client source
MOSH_RS_SERVER_SHA256=$(scripts/server-hashes.sh "$work/servers")
export MOSH_RS_SERVER_SHA256
client release
unset MOSH_RS_SERVER_SHA256

### Release files: good ones, and a changed one whose .sha256 matches it.

pack() { # DIR TARGET SERVER
    local name=mosh-rs-v$version-$2 out=$work/web/$1/download/v$version
    mkdir -p "$out" "$work/pack/$name"
    cp "$3" "$work/pack/$name/mosh-server"
    cp README.md LICENSE "$work/pack/$name/"
    tar czf "$out/$name.tar.gz" -C "$work/pack" "$name"
    (cd "$out" && sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")
    rm -r "$work/pack"
}
for t in "${targets[@]}"; do
    pack good "$t" "$work/servers/mosh-server-$t/mosh-server"
    printf '#!/bin/sh\necho CHANGED\n' >"$work/changed"
    pack changed "$t" "$work/changed"
done
cp -r "$work/web/good" "$work/web/damaged"
for f in "$work/web/damaged/download/v$version"/*.tar.gz; do printf 'x' >>"$f"; done
python3 -I -m http.server --bind 127.0.0.1 --directory "$work/web" "$web" >"$work/web.log" 2>&1 &
web_pid=$!

### Hosts

ssh-keygen -q -t ed25519 -N '' -f "$work/key"
docker network create --internal "$id" >/dev/null

setup_users='
for u in user two race cut fish csh ro noexec full; do
  sh=/bin/sh; [ $u = fish ] && sh=$(command -v fish); [ $u = csh ] && sh=$(command -v tcsh)
  [ -n "$sh" ] || continue
  if command -v useradd >/dev/null; then useradd -m -s $sh $u; else adduser -D -s $sh $u; fi
  echo "$u:pass-$u" | chpasswd
done
mkdir -p /run/sshd /etc/ssh/keys; ssh-keygen -A
printf "%s\n" "AuthorizedKeysFile /etc/ssh/keys/all" "PasswordAuthentication yes" "MaxStartups 50" >/etc/ssh/test.conf
touch /etc/ssh/sshd_config; cat /etc/ssh/test.conf /etc/ssh/sshd_config >/etc/ssh/sshd_test'
# x86_64 containers on an arm64 machine: binfmt_misc runs the emulator at a
# path inside the container, so a static one is copied there.
emulator=
hosts=(debian alpine arm32 amd64)
if [ "$(uname -m)" != x86_64 ]; then
    binfmt=/proc/sys/fs/binfmt_misc/qemu-x86_64
    if [ -e $binfmt ]; then
        emulator="COPY --from=qemu /usr/bin/qemu-x86_64 $(sed -n 's/^interpreter //p' $binfmt)"
    else
        echo "SKIPPED: the x86_64 host (no $binfmt; sudo systemctl restart systemd-binfmt)"
        hosts=(debian alpine arm32)
    fi
fi
has() { [[ " ${hosts[*]} " == *" $1 "* ]]; }
# qemu cannot run the sandbox of OpenSSH's sshd, so those run dropbear, which
# reads the key from the home directory.
dropbear='["dropbear", "-R", "-E", "-F"]'
# The arm64 kernel says aarch64 to a 32-bit container unless asked not to.
sshd='["/usr/sbin/sshd", "-D", "-e", "-f", "/etc/ssh/sshd_test"]'
build() { # TAG PLATFORM BASE INSTALL-COMMAND [EMULATOR-LINE [SERVER]]
    docker build -q --platform "$2" -t "$id-$1" - >/dev/null <<DOCKER
${5:+FROM --platform=linux/$(docker version -f '{{.Server.Arch}}') tonistiigi/binfmt AS qemu}
FROM $3
${5:-}
RUN $4
RUN echo $(base64 -w0 <<<"$setup_users") | base64 -d | sh
CMD ${6:-$sshd}
DOCKER
}
start() { # NAME IMAGE [docker args]: sets ip_NAME
    local name=$1 image=$2 ip
    shift 2
    containers+=("$id-$name")
    docker run -d --name "$id-$name" --network "$id" "$@" "$id-$image" >/dev/null
    # Not in the image, so that the next run finds every layer in the cache.
    docker exec -i "$id-$name" sh -c 'cat >/etc/ssh/keys/all; chmod 644 /etc/ssh/keys/all
        if command -v dropbear >/dev/null; then for h in /home/*; do
            mkdir -p "$h/.ssh"; cp /etc/ssh/keys/all "$h/.ssh/authorized_keys"; chown -R "${h##*/}" "$h/.ssh"
        done; fi' <"$work/key.pub"
    ip=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$id-$name")
    printf -v "ip_$name" %s "$ip"
    for _ in $(seq 100); do
        if (exec 3<>"/dev/tcp/$ip/22") 2>/dev/null; then return; fi
        sleep 0.1
    done
    echo "no sshd in $name" >&2
    docker logs "$id-$name" >&2
    exit 1
}
apt='apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends'
images=("$id-debian" "$id-alpine" "$id-arm32" "$id-amd64" "$id-stock")
bases=(debian:12 alpine:3 arm32v7/debian:12 amd64/alpine:3)
for b in "${bases[@]}"; do docker image inspect "$b" >/dev/null 2>&1 || images+=("$b"); done
build debian "linux/$(docker version -f '{{.Server.Arch}}')" debian:12 "$apt openssh-server fish tcsh" & jobs_=($!)
build alpine "linux/$(docker version -f '{{.Server.Arch}}')" alpine:3 "apk add -q openssh-server" & jobs_+=($!)
build arm32 linux/arm/v7 arm32v7/debian:12 "$apt openssh-server" "" "${sshd/[/[\"linux32\", }" & jobs_+=($!)
! has amd64 || build amd64 linux/amd64 amd64/alpine:3 "apk add -q dropbear openssh-keygen" "$emulator" "$dropbear" & jobs_+=($!)
for j in "${jobs_[@]}"; do wait "$j" || { echo "an image did not build" >&2; exit 1; }; done
build stock "linux/$(docker version -f '{{.Server.Arch}}')" "$id-debian" "$apt mosh locales-all"

start debian debian --tmpfs /home/ro:ro --tmpfs /home/noexec:noexec,mode=777 --tmpfs /home/full:size=200k,mode=777
start alpine alpine
start arm32 arm32 --platform linux/arm/v7
! has amd64 || start amd64 amd64 --platform linux/amd64
start stock stock

### Running mosh in a terminal

mkdir "$work/home"
sshopts="ssh -F /dev/null -i $work/key -o IdentitiesOnly=yes -o UserKnownHostsFile=$work/known -o StrictHostKeyChecking=accept-new -o LogLevel=ERROR"
mosh_cmd() { # CLIENT RELEASES ARGS...: the command line, quoted
    local client=$1 releases=$2
    shift 2
    printf '%q ' env TERM=xterm-256color LANG=C.UTF-8 "MOSH_RS_RELEASES_URL=http://127.0.0.1:$web/$releases" \
        "$work/$client/mosh" "--ssh=${ssh_override:-$sshopts}" -p 62301:62399 "$@"
}
pane() { # NAME COMMAND: run it in a new terminal
    tmux -S "$work/tmux" -f /dev/null new-session -d -s "$1" -x 150 -y 50 "$2; echo EXIT=\$?; sleep 600"
}
screen() { tmux -S "$work/tmux" capture-pane -p -J -S - -t "$1"; }
keys() { tmux -S "$work/tmux" send-keys -t "$1" "${@:2}" Enter; }
wait_for() { # NAME TEXT [SECONDS]
    for _ in $(seq $((${3:-20} * 10))); do
        if screen "$1" | grep -q -e "$2"; then return 0; fi
        sleep 0.1
    done
    echo "      no '$2' on the screen of $1:"
    screen "$1" | sed '/^$/d; s/^/      | /'
    return 1
}
expect() { # CASE NAME TEXT...: every text appears, in any order, before the end
    local case=$1 name=$2 t good=1
    shift 2
    for t in "$@"; do wait_for "$name" "$t" || { good=; break; }; done
    if [ -n "$good" ]; then ok "$case"; else bad "$case"; fi
}
hide() { if screen "$2" | grep -q -e "$3"; then bad "$1: the screen has '$3'"; else ok "$1"; fi; }
logins() { docker logs "$id-$1" 2>&1 | grep -c -e '^Accepted' -e 'auth succeeded' || true; }
on() { docker exec "$id-$1" sh -c "$2"; }
session=(-- sh -c 'echo "SESSION on $(uname -m)"; sleep 1.5')

### Cases

for h in "${hosts[@]}"; do
    ip=ip_$h; ip=${!ip}
    # dropbear under qemu cannot open a terminal.
    pty=(); [ $h != amd64 ] || pty=(--no-ssh-pty)
    pane "$h" "$(mosh_cmd release good "${pty[@]}" "user@$ip" "${session[@]}")"
    expect "$h: first connect asks" "$h" 'has no mosh-server' 'the SHA-256 built into this mosh' 'Install it and connect?'
    [ "$h" != debian ] || screen debian | sed '/^$/d; s/^/      | /'
    if [ -z "$(on $h 'ls -A /home/user/.local 2>/dev/null')" ]; then ok "$h: nothing on the host before the answer"; else bad "$h: files before the answer"; fi
    keys "$h" y
    expect "$h: installs, connects and runs the command" "$h" 'SESSION on' 'EXIT=0'
    n=$(logins $h)
    [ "$n" = 2 ] && ok "$h: first connect used 2 logins" || bad "$h: first connect used $n logins"
    pane "$h-again" "$(mosh_cmd release good "${pty[@]}" "user@$ip" "${session[@]}")"
    expect "$h: second connect" "$h-again" 'SESSION on' 'EXIT=0'
    hide "$h: second connect does not ask" "$h-again" 'has no mosh-server'
    n=$(logins $h)
    [ "$n" = 3 ] && ok "$h: second connect used 1 login" || bad "$h: second connect used $((n - 2)) logins"
    echo "      $(on $h 'ls -lA /home/user/.local/bin | tail -n +2; uname -m' | tr '\n' ' ')"
done

d=$ip_debian
### Sessions there (PLAN.md 13.1): found without --server, and so is the
### relay (13.2), which every one of them needs because of --relay=always
pane ls-none "$(mosh_cmd release good --ls "two@$d")"
expect "--ls on a host without a server: clear message, no offer" ls-none 'There is no mosh-server on two@' 'EXIT=255'
pane attach-none "$(mosh_cmd release good --install-server --attach "two@$d")"
expect "--attach on a host without a server: clear message, nothing installed" attach-none 'There is no mosh-server on two@' 'EXIT=10'
hide "--attach on a host without a server: nothing is downloaded" attach-none 'download:'
pane first "$(mosh_cmd release good --install-server --relay=always "race@$d" -- sh -c 'echo "PID $$"; exec cat')"
expect "a session over ssh, relayed by the server just installed" first 'PID '
tmux -S "$work/tmux" send-keys -t first C-^ d
expect "the way back names the installed server" first "To come back: .*--server='~/.local/bin/mosh-server' --attach race@" 'EXIT=0'
back=$(tmux -S "$work/tmux" capture-pane -p -J -S - -t first | sed -n 's/.*To come back: //p')
pane ls "$(mosh_cmd release good --ls "race@$d")"
expect "--ls finds the installed server" ls '^1 *detached' 'EXIT=0'
for how in "$back" "$(mosh_cmd release good --relay=always --attach "race@$d")"; do
    pane back "export TERM=xterm-256color LANG=C.UTF-8; $how"
    expect "attach over ssh:${how##*LogLevel=ERROR}" back 'PID '
    tmux -S "$work/tmux" send-keys -t back C-^ d
    wait_for back 'EXIT=0' && tmux -S "$work/tmux" kill-session -t back
done
pane end "$(mosh_cmd release good --kill "race@$d" 1)"
expect "--kill finds the installed server" end 'Session 1 .*was ended' 'EXIT=0'
on debian 'rm -r /home/race/.local'

pane refuse "$(mosh_cmd release good "two@$d")"
wait_for refuse 'Install it and connect?' && keys refuse n
expect "refusal: nothing installed, exit 10" refuse 'Nothing was installed' 'EXIT=10'
pane enter "$(mosh_cmd release good "two@$d")"
wait_for enter 'Install it and connect?' && keys enter ''
expect "refusal: Enter alone means no" enter 'Nothing was installed' 'EXIT=10'

out=$(eval "$(mosh_cmd release good "two@$d" -- echo 'a b')" </dev/null 2>&1) && code=0 || code=$?
echo "$out" | sed 's/^/      | /'
if [ "$code" = 10 ] && grep -q 'Did not find mosh server startup message' <<<"$out" && ! grep -q 'y/N' <<<"$out"; then
    ok "no terminal: no question, today's failure, exit 10"; else bad "no terminal: exit $code"; fi
again=$(grep -- '--install-server' <<<"$out" | tail -1)

pane changed "$(mosh_cmd release changed --install-server "two@$d")"
expect "changed server with a matching .sha256: release client refuses it" changed 'not the expected file' 'Nothing was installed' 'EXIT=10'
pane damaged "$(mosh_cmd source damaged --install-server "two@$d")"
expect "damaged archive: source client refuses it" damaged 'not the expected file' 'Nothing was installed' 'EXIT=10'
pane missing "$(mosh_cmd release nowhere --install-server "two@$d")"
expect "no such release: clear message" missing 'could not download' 'Nothing was installed' 'EXIT=10'
mkdir "$work/nocurl" && for p in ssh sh env; do ln -s "$(command -v $p)" "$work/nocurl/$p"; done
pane nocurl "PATH=$work/nocurl $(mosh_cmd release good --install-server "two@$d")"
expect "no curl or wget on the client: clear message" nocurl 'neither curl nor wget' 'EXIT=10'
if [ -z "$(on debian 'ls -A /home/two/.local 2>/dev/null')" ]; then ok "after refusals and bad downloads the host is untouched"; else bad "files left in /home/two"; fi

fake_uname() { # HOST SYSTEM CPU
    on "$1" "printf '#!/bin/sh\n[ \$1 = -s ] && echo $2 || echo $3\n' >/usr/local/bin/uname; chmod +x /usr/local/bin/uname"
}
fake_uname arm32 Linux armv6l
pane armv6 "$(mosh_cmd release good --install-server "two@$ip_arm32" "${session[@]}")"
expect "ARMv6 system: installs and connects" armv6 'SESSION on armv6l' 'EXIT=0' 'arm-unknown-linux-musleabihf.tar.gz'
on arm32 'rm /usr/local/bin/uname'
for h in debian:aarch64-unknown-linux-musl arm32:armv7-unknown-linux-musleabihf amd64:x86_64-unknown-linux-musl; do
    has "${h%%:*}" || continue
    want=$(sha256sum <"$work/servers/mosh-server-${h#*:}/mosh-server")
    [ "$(on "${h%%:*}" 'cat /home/user/.local/bin/mosh-server' | sha256sum)" = "$want" ] && ok "${h%%:*} has the ${h#*:} server" || bad "${h%%:*} has another server"
done

# The printed command itself, as a user would paste it.
pane advance "export MOSH_RS_RELEASES_URL=http://127.0.0.1:$web/good TERM=xterm-256color LANG=C.UTF-8; ${again/echo \'a b\'/sh -c \'echo SESSION yes; sleep 1.5\'}"
expect "the printed --install-server command installs without a question" advance 'SESSION yes' 'EXIT=0'
hide "--install-server: no question" advance 'y/N'

for u in ro:read-only noexec:noexec full:'disk full'; do
    pane "${u%%:*}" "$(mosh_cmd release good --install-server "${u%%:*}@$d")"
    expect "${u#*:} home: clear message" "${u%%:*}" 'mosh-server was not installed:' "${u#*:}" 'EXIT=10'
    screen "${u%%:*}" | grep 'was not installed' | sed 's/^/      | /'
done
left=$(on debian 'find /home/noexec /home/full -type f')
[ -z "$left" ] && ok "failed installs leave no file" || bad "left over: $left"

for u in fish csh; do
    pane $u "$(mosh_cmd release good --install-server "$u@$d" "${session[@]}")"
    expect "$u login shell: installs and connects" $u 'SESSION on' 'EXIT=0'
    pane $u-again "$(mosh_cmd release good "$u@$d" "${session[@]}")"
    expect "$u login shell: second connect" $u-again 'SESSION on' 'EXIT=0'
done

# An ssh that sends only the first 300000 bytes of the server, then stalls.
cat >"$work/cutssh" <<SH
#!/bin/sh
case "\$*" in *"mosh-server.XXXXXX"*) (head -c 300000; sleep "\${STALL:-0}") | $sshopts "\$@" ;; *) exec $sshopts "\$@" ;; esac
SH
chmod +x "$work/cutssh"
ssh_override=$work/cutssh
pane cut "$(mosh_cmd release good --install-server "cut@$d")"
expect "transfer cut short: clear message" cut 'the transfer was interrupted' 'EXIT=10'
export STALL=60
pane kill "STALL=60 $(mosh_cmd release good --install-server "cut@$d")"
for _ in $(seq 100); do partial=$(on debian 'ls -A /home/cut/.local/bin' 2>/dev/null) && [ -n "$partial" ] && break; sleep 0.1; done
sleep 0.5
tmux -S "$work/tmux" kill-session -t kill
for p in $(pgrep -f "^ssh .*$work/key.*cut@$d" || true); do kill -9 "$p"; done
for _ in $(seq 50); do [ -z "$(on debian 'ls -A /home/cut/.local/bin')" ] && break; sleep 0.1; done
left=$(on debian 'ls -A /home/cut/.local/bin')
[ -n "$partial" ] && [ -z "$left" ] && ok "client killed during the transfer: had $partial, nothing left" || bad "killed: had '$partial', left '$left'"
unset ssh_override STALL
pane after "$(mosh_cmd release good --install-server "cut@$d" "${session[@]}")"
expect "after an interrupted install the next one works" after 'SESSION on' 'EXIT=0'

for i in 1 2 3 4; do pane race$i "$(mosh_cmd release good --install-server "race@$d" -- sh -c 'echo "SESSION on $(uname -m)"; sleep 8')"; done
for i in 1 2 3 4; do expect "four installs at once: $i connects" race$i 'SESSION on'; done
for i in 1 2 3 4; do expect "four installs at once: $i ends normally" race$i 'EXIT=0'; done
left=$(on debian 'ls -A /home/race/.local/bin')
[ "$left" = mosh-server ] && ok "four installs at once: one file" || bad "race left: $left"

on debian 'mkdir -p /home/two/.local/bin; rm /home/two/.local/bin/mosh-server; echo mine >/home/two/.local/bin/mosh-server; chown -R two /home/two/.local'
pane mine "$(mosh_cmd release good --install-server "two@$d")"
expect "an existing file with that name: clear message" mine 'already exists but is not a program' 'EXIT=10'
[ "$(on debian 'cat /home/two/.local/bin/mosh-server')" = mine ] && ok "the existing file is unchanged" || bad "the existing file changed"

pane stock "$(mosh_cmd release good --install-server "user@$ip_stock" -- sh -c 'echo "SESSION by $(ls -l /proc/$PPID/exe)"; sleep 1.5')"
expect "stock mosh 1.4 on the host is used" stock 'SESSION by .*/usr/bin/mosh-server' 'EXIT=0'
[ -z "$(on stock 'ls -A /home/user/.local 2>/dev/null')" ] && [ "$(logins stock)" = 1 ] && ok "stock host: nothing installed, 1 login" || bad "stock host was changed"
if [ -x /usr/bin/mosh-client ]; then
    pane stockclient "$(mosh_cmd release good --client=/usr/bin/mosh-client "user@$d" "${session[@]}")"
    expect "stock 1.4 mosh-client with the installed server" stockclient 'SESSION on' 'EXIT=0'
fi
pane server "$(mosh_cmd release good --server=mosh-server "user@$d")"
expect "--server: mosh.pl's command, no offer" server 'Did not find mosh server startup message' 'EXIT=10'
hide "--server: no question" server 'has no mosh-server'

pane remote "$(mosh_cmd release good --install-server --experimental-remote-ip=remote "cut@$ip_alpine" "${session[@]}")"
expect "--experimental-remote-ip=remote: installs and connects" remote 'SESSION on' 'EXIT=0'

before=$(logins alpine)
ssh_override="ssh -F /dev/null -o PubkeyAuthentication=no -o UserKnownHostsFile=$work/known"
pane password "$(mosh_cmd source good "two@$ip_alpine" "${session[@]}")"
unset ssh_override
wait_for password "password:" && keys password pass-two
expect "password login, source client: says what is not checked" password 'has no built-in SHA-256' 'Install it and connect?'
keys password y
for _ in $(seq 100); do [ "$(screen password | grep -c 'password:')" = 2 ] && break; sleep 0.1; done
keys password pass-two
expect "password login: installs and connects" password 'SESSION on' 'EXIT=0'
echo "      password questions: $(screen password | grep -c 'password:'), logins: $(($(logins alpine) - before))"

fake_uname alpine FreeBSD amd64
pane unknown "$(mosh_cmd release good --install-server "race@$ip_alpine")"
expect "unknown system: clear message" unknown 'has no mosh-server to install on this system (FreeBSD amd64)' 'EXIT=10'

echo
echo "$failures failed; ${SECONDS}s"
[ "$failures" = 0 ]
