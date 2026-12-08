#!/bin/bash
# Mosh: the mobile shell
# Copyright 2012 Keith Winstein
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program.  If not, see <http://www.gnu.org/licenses/>.
#
# Ported from: (new; test tooling)
#
# netem.sh: runs `bench --netem` between two network namespaces joined by
# veth pairs shaped with tc netem (tools/bench/README.md, "netem mode").
#
#   tools/bench/netem.sh OUTDIR [bench options...]
#
# Needs root (re-runs itself with sudo); the mosh processes run as the
# invoking user. Writes OUTDIR/table.txt (the result table), OUTDIR/raw.log
# (every sample, the qdiscs and the load average) and OUTDIR/run.txt (the
# command, machine and versions). Builds nothing: run
# `cargo build --release -p mosh -p mosh-tools` first.
#
# Topology (the names and addresses are also constants in netem.rs):
#   namespace moshbench-cli: mbc1 10.77.1.1/24, mbc2 10.77.2.1/24
#   namespace moshbench-srv: mbs1 10.77.1.2/24, mbs2 10.77.2.2/24
# Pair 1 carries mosh-rs and pair 2 mosh 1.4.0, so the byte counters of
# each veth belong to one implementation. bench sets the same netem qdisc
# on all four ends. sshd runs in moshbench-srv on both addresses for the
# launcher metric.

set -euo pipefail

if [ "$(id -u)" != 0 ]; then
    exec sudo "$0" "$@"
fi
if [ $# -lt 1 ]; then
    echo "usage: $0 OUTDIR [bench options...]" >&2
    exit 2
fi
: "${SUDO_UID:?run as a normal user (it re-runs itself with sudo)}"
: "${SUDO_GID:?}"
user=$(id -nu "$SUDO_UID")

out=$1
shift
repo=$(cd "$(dirname "$0")/../.." && pwd)
bench=${BENCH:-$repo/target/release/bench}
[ -x "$bench" ] || { echo "$bench is missing (cargo build --release -p mosh -p mosh-tools)" >&2; exit 1; }

CLI=moshbench-cli
SRV=moshbench-srv
dir=

# Processes left in a namespace keep it alive after `ip netns del`, so they
# are killed first. Runs on every exit, including errors and Ctrl-C.
cleanup() {
    for ns in $CLI $SRV; do
        if ip netns list | grep -qw "$ns"; then
            pids=$(ip netns pids "$ns" || true)
            echo "$pids" | xargs -r kill -9 2>/dev/null || true
            ip netns del "$ns" || true
        fi
    done
    [ -z "$dir" ] || rm -rf "$dir"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP

cleanup # namespaces left by an earlier run that was killed with SIGKILL
dir=$(mktemp -d /tmp/moshbench.XXXXXX)
chmod 755 "$dir"

ip netns add $CLI
ip netns add $SRV
ip -n $CLI link set lo up
ip -n $SRV link set lo up
for i in 1 2; do
    ip link add mbc$i netns $CLI type veth peer name mbs$i netns $SRV
    ip -n $CLI addr add 10.77.$i.1/24 dev mbc$i
    ip -n $SRV addr add 10.77.$i.2/24 dev mbs$i
    ip -n $CLI link set mbc$i up
    ip -n $SRV link set mbs$i up
done

# sshd for the launcher metric: key login for the invoking user only, no
# PAM (so no motd scripts in the timing), LANG set for mosh-server.
ssh-keygen -q -t ed25519 -N '' -f "$dir/host_key"
ssh-keygen -q -t ed25519 -N '' -f "$dir/id_ed25519" -C moshbench
chown "$SUDO_UID:$SUDO_GID" "$dir/id_ed25519" "$dir/id_ed25519.pub"
cp "$dir/id_ed25519.pub" "$dir/authorized_keys"
cat >"$dir/sshd_config" <<EOF
ListenAddress 10.77.1.2:22
ListenAddress 10.77.2.2:22
HostKey $dir/host_key
PidFile $dir/sshd.pid
AuthorizedKeysFile $dir/authorized_keys
AllowUsers $user
StrictModes no
UsePAM no
PasswordAuthentication no
KbdInteractiveAuthentication no
PrintMotd no
PrintLastLog no
SetEnv LANG=C.UTF-8
LogLevel ERROR
EOF
mkdir -p /run/sshd
ip netns exec $SRV /usr/sbin/sshd -f "$dir/sshd_config"

mkdir -p "$out"
{
    echo "command: tools/bench/netem.sh $out $*"
    echo "date:    $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "commit:  $(git -c safe.directory='*' -C "$repo" rev-parse HEAD)"
    echo "kernel:  $(uname -srvm)"
    echo "cpu:     $(lscpu | sed -n 's/^Model name: *//p') x $(nproc)"
    echo "memory:  $(free -g | awk '/^Mem:/{print $2}') GiB"
    echo "tools:   $(tc -V), $(ssh -V 2>&1)"
    echo "mosh:    $(/usr/bin/mosh-client --version 2>&1 | head -1)"
    echo "load at start: $(cut -d' ' -f1-3 /proc/loadavg)"
} >"$out/run.txt"

set +e
"$bench" --netem "$dir" "$@" 2>&1 >"$out/table.txt" | tee "$out/raw.log" >&2
status=${PIPESTATUS[0]}
set -e
echo "load at end: $(cut -d' ' -f1-3 /proc/loadavg)" >>"$out/run.txt"
echo "bench exit status: $status" >>"$out/run.txt"
chown -R "$SUDO_UID:$SUDO_GID" "$out"
cat "$out/table.txt"
exit "$status"
