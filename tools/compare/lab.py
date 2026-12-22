"""One client, one router and one server, each in its own container with its
own network namespace, joined by veth pairs. Nothing touches the host's
network: the containers start with `--network none` and the veth pairs are
created inside them.

    client c (10.1.0.2 wlan0, 10.2.0.2 wwan0) -- router r -- server s (10.9.0.2)

The router's qdiscs are the bad network, so neither end's TCP sees a queue
that a real host would not have. Needs docker and passwordless sudo (for
nsenter).
"""
import json
import os
import subprocess
import time
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
IMAGE = "mosh-compare"
LABEL = "mosh-compare"

# What a login gives a process and `docker exec` does not.
LOGIN = ("-w", "/home/bench", "-e", "HOME=/home/bench", "-e", "USER=bench", "-e", "SHELL=/bin/bash",
         "-e", "PATH=/home/bench/.local/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin")

# Fixed neighbours: the bad network is meant to be beyond the first router.
# With ARP on it, an outage makes the kernel forget the router and ask for it
# once a second, which adds up to a second to every tool's recovery.
ROUTER_MAC, OTHER_MAC = "02:00:00:00:00:01", "02:00:00:00:00:02"
NEIGHBOUR = ("ip", "neigh", "replace")

# One-way settings, applied in each direction.
NETS = {
    "clean": dict(rtt=0, text="clean (no delay)"),
    "100ms": dict(rtt=100, text="100 ms"),
    "100ms-5%": dict(rtt=100, loss=5, text="100 ms, 5% loss each way"),
    "300ms-20%": dict(rtt=300, loss=20, text="300 ms, 20% loss each way"),
    "narrow": dict(rtt=100, rate="256kbit", buffer=64_000, text="256 kbit/s, 100 ms, 2 s buffer"),
    "slow": dict(rtt=100, rate="1mbit", buffer=256_000, text="1 Mbit/s, 100 ms, 2 s buffer"),
}


def sh(*argv, check=True, **kw):
    r = subprocess.run(argv, text=True, capture_output=True, **kw)
    if check and r.returncode:
        raise RuntimeError(f"{' '.join(argv)[:300]}: exit {r.returncode}: {(r.stderr or r.stdout)[-600:]}")
    return r.stdout


class Lab:
    def __init__(self, tool, net, mosh_rs):
        self.tool, self.id = tool, uuid.uuid4().hex[:8]
        self.n = 0  # sessions opened
        self.moved = False
        self.pid = {}
        try:
            for role in "crs":
                self.start(role, tool.build or mosh_rs)
            self.wire()
            self.accounts()
            tool.server(self)
            tool.client(self)
            self.impair(net)
        except BaseException:
            self.close()
            raise

    def start(self, role, mosh_rs):
        argv = ["docker", "run", "-d", "--rm", "--init", "--network", "none", "--label", f"{LABEL}={os.getpid()}",
                "--name", f"cmp-{self.id}-{role}", "--hostname", {"c": "client", "r": "router", "s": "server"}[role],
                "--add-host", "server:10.9.0.2", "--security-opt", "no-new-privileges",
                "--pids-limit", "512", "--memory", "2g"]
        if role != "r":
            argv += ["-v", f"{HERE}/inner:/bench:ro", "-v", f"{mosh_rs}:/opt/mosh-rs:ro"]
        sh(*argv, IMAGE, "sleep", "infinity")
        self.pid[role] = sh("docker", "inspect", "-f", "{{.State.Pid}}", f"cmp-{self.id}-{role}").strip()

    def close(self):
        sh("docker", "rm", "-f", *(f"cmp-{self.id}-{r}" for r in "crs"), check=False)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    # ---- running things

    def exec(self, role, cmd, root=False, check=True):
        """A shell command in a container, as the ordinary user."""
        user = "root" if root else "bench"
        return sh("docker", "exec", "-u", user, *(() if root else LOGIN), f"cmp-{self.id}-{role}",
                  "bash", "-c", cmd, check=check)

    def spawn(self, role, cmd):
        sh("docker", "exec", "-d", "-u", "bench", *LOGIN, f"cmp-{self.id}-{role}", "bash", "-c", cmd)

    def driver(self, cmd, argv, **opts):
        """Starts inner/driver.py in the client container; reads its events."""
        full = ["docker", "exec", "-i", "-u", "bench", *LOGIN, "-e", "PYTHONDONTWRITEBYTECODE=1", f"cmp-{self.id}-c", "python3", "/bench/driver.py", cmd]
        for k, v in opts.items():
            full += [f"--{k}", str(v)]
        full.append(json.dumps(argv))
        return subprocess.Popen(full, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def drive(self, cmd, argv, **opts):
        """Runs the driver to its end; returns {event name: event}."""
        p = self.driver(cmd, argv, **opts)
        out, err = p.communicate()
        ev = {e["ev"]: e for e in map(json.loads, out.splitlines())}
        if p.returncode or not ev:
            raise RuntimeError(f"driver {cmd} {argv}: {err[-800:]}")
        return ev

    def argv(self, argv=None):
        """The tool's command, with a new session name where it takes one."""
        self.n += 1
        return [a.replace("@N@", str(self.n)) for a in argv or self.tool.cmd]

    # ---- the network

    def net(self, role, *argv, check=True):
        return sh("sudo", "-n", "nsenter", "-t", self.pid[role], "-n", *argv, check=check)

    def wire(self):
        for dev, role, addr in (("wlan0", "c", "10.1.0"), ("wwan0", "c", "10.2.0"), ("eth0", "s", "10.9.0")):
            r = "r" + dev
            self.net("r", "ip", "link", "add", r, "address", ROUTER_MAC, "type", "veth", "peer", "name", dev, "address", OTHER_MAC,
                     "netns", self.pid[role])
            self.net("r", "ip", "addr", "add", addr + ".1/24", "dev", r)
            self.net("r", "ip", "link", "set", r, "up")
            self.net("r", *NEIGHBOUR, addr + ".2", "lladdr", OTHER_MAC, "dev", r, "nud", "permanent")
            self.net(role, "ip", "addr", "add", addr + ".2/24", "dev", dev)
            # Real links carry MTU-sized packets: without this one "lost
            # packet" would be a 64 kB segment.
            for who, d in (("r", r), (role, dev)):
                self.net(who, "ethtool", "-K", d, "tso", "off", "gso", "off", "gro", "off", "tx-udp-segmentation", "off", check=False)
        self.net("r", "sysctl", "-qw", "net.ipv4.ip_forward=1")
        self.net("s", "ip", "link", "set", "eth0", "up")
        self.net("s", *NEIGHBOUR, "10.9.0.1", "lladdr", ROUTER_MAC, "dev", "eth0", "nud", "permanent")
        self.net("s", "ip", "route", "add", "default", "via", "10.9.0.1")
        self.net("c", "ip", "link", "set", "wlan0", "up")
        self.net("c", *NEIGHBOUR, "10.1.0.1", "lladdr", ROUTER_MAC, "dev", "wlan0", "nud", "permanent")
        self.net("c", "ip", "route", "add", "default", "via", "10.1.0.1")

    def impair(self, net, extra_loss=None):
        p = NETS[net]
        loss = extra_loss if extra_loss is not None else p.get("loss", 0)
        for dev in ("rwlan0", "rwwan0", "reth0"):
            self.net("r", "tc", "qdisc", "replace", "dev", dev, "root", "handle", "1:", "netem", "limit", "100000",
                     "delay", f"{p['rtt'] / 2}ms", "loss", f"{loss}%")
            if "rate" in p:
                self.net("r", "tc", "qdisc", "replace", "dev", dev, "parent", "1:1", "handle", "10:", "tbf",
                         "rate", p["rate"], "burst", "3000", "limit", str(p["buffer"]))

    def move(self):
        """The client leaves Wi-Fi and gets another address on another network."""
        assert not self.moved, "one address change per lab"
        self.moved = True
        t = time.monotonic()
        self.net("c", "sh", "-c", "ip link set wlan0 down; ip addr flush dev wlan0; ip link set wwan0 up; "
                                  f"{' '.join(NEIGHBOUR)} 10.2.0.1 lladdr {ROUTER_MAC} dev wwan0 nud permanent; "
                                  "ip route replace default via 10.2.0.1")
        return t

    def block_udp(self):
        for rule in ("add table ip cmp", "add chain ip cmp blocked { type filter hook forward priority 0; }",
                     "add rule ip cmp blocked ip protocol udp drop"):
            self.net("r", "nft", rule)

    def sent(self, unit="bytes"):
        """Bytes, or packets, each end has put on the wire so far: (client, server)."""
        def rx(dev):
            return json.loads(self.net("r", "ip", "-j", "-s", "link", "show", dev))[0]["stats64"]["rx"][unit]
        return rx("rwlan0") + rx("rwwan0"), rx("reth0")

    # ---- the two machines

    def accounts(self):
        self.exec("s", "ssh-keygen -A >/dev/null; printf 'UsePAM no\\nPrintMotd no\\nPrintLastLog no\\n"
                       "AcceptEnv LANG LC_*\\nSetEnv LANG=C.UTF-8\\n' >/etc/ssh/sshd_config.d/00-cmp.conf; /usr/sbin/sshd", root=True)
        hostkey = self.exec("s", "cat /etc/ssh/ssh_host_ed25519_key.pub")
        self.exec("c", f"mkdir -m700 .ssh; ssh-keygen -q -t ed25519 -N '' -f .ssh/id_ed25519; "
                       f"echo 'server {hostkey.strip()}' >.ssh/known_hosts; "
                       f"printf 'Host server\\n  HostKeyAlgorithms ssh-ed25519\\n' >.ssh/config; chmod 600 .ssh/config")
        pub = self.exec("c", "cat .ssh/id_ed25519.pub").strip()
        prof = "PS1=$'\\u28ff '\n"
        for role in "cs":
            self.exec(role, f"cat >.bash_profile <<'X'\n{prof}X\nmkdir -p .config")
        self.exec("s", f"mkdir -m700 .ssh; echo '{pub}' >.ssh/authorized_keys; chmod 600 .ssh/authorized_keys")
        self.wait_port(22)

    def wait_port(self, port):
        self.exec("c", f"for i in $(seq 50); do (exec 3<>/dev/tcp/server/{port}) 2>/dev/null && exit 0; sleep 0.1; done; exit 1")

    def memory(self, role):
        """[(program, resident kB, anonymous kB)] of a container's processes.

        Not PSS: it splits shared pages among all who map them, and the
        labs that happen to run at the same time map the same image files."""
        out = []
        for line in sh("docker", "top", f"cmp-{self.id}-{role}", "-eo", "pid,comm").splitlines()[1:]:
            pid, comm = line.split(None, 1)
            roll = sh("sudo", "-n", "cat", f"/proc/{pid}/smaps_rollup", check=False)
            kb = {x.split(":")[0]: int(x.split()[1]) for x in roll.splitlines() if x.endswith("kB")}
            if kb:
                out.append((comm.strip(), kb["Rss"], kb["Anonymous"]))
        return out


def sweep():
    """Removes containers of runs that were killed."""
    for line in sh("docker", "ps", "-a", "--format", "{{.ID}} {{.Label \"%s\"}}" % LABEL).splitlines():
        cid, _, pid = line.partition(" ")
        if pid and not os.path.exists(f"/proc/{pid}"):
            sh("docker", "rm", "-f", cid, check=False)
