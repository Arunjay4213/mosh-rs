"""How each program is set up and started, following its own documentation.

Every entry is a class with:
  name      column heading
  server(lab)   starts what the server needs besides sshd (default: nothing)
  client(lab)   per-client setup before the network is made bad
  cmd           argv that opens a new session
  killable      (argv for a session that should outlive its client,
                 argv that returns to it), or None with `why_not`
  udp_blocked   extra argv variants its docs give for networks without UDP
"""


class Tool:
    name = "?"
    cmd = []
    killable = None
    why_not = ""
    udp_blocked = {}
    build = None  # directory of another mosh-rs build
    history = "its output goes to the terminal as it comes"

    def server(self, lab):
        pass

    def client(self, lab):
        pass


class Local(Tool):
    """No network and no remote shell: the floor of the measuring itself."""

    name = "local"
    cmd = ["bash", "-l"]
    why_not = "not a remote shell"


class Ssh(Tool):
    name = "ssh"
    cmd = ["ssh", "server"]
    why_not = "sshd ends the shell when the connection closes"


class Mosh(Tool):
    name = "mosh 1.4"
    cmd = ["mosh", "server"]
    why_not = "mosh 1.4 has no way to attach to a running mosh-server"
    history = "draws on the alternate screen"


class MoshRs(Tool):
    name = "mosh-rs"
    cmd = ["/opt/mosh-rs/mosh", "--client=/opt/mosh-rs/mosh-client", "--server=/opt/mosh-rs/mosh-server", "server"]
    # v0.1 cannot reattach. When v0.2's syntax is known, set `killable` here
    # to (cmd, [*cmd[:-1], "attach", ...]) and rerun.
    why_not = "mosh-rs v0.1 has no way to attach to a running mosh-server"
    history = "draws on the alternate screen"


class MoshRsScrollback(MoshRs):
    name = "mosh-rs --scrollback"
    cmd = [*MoshRs.cmd[:-1], "--scrollback", "server"]
    history = "keeps history in the terminal"


class TsshQuic(Tool):
    name = "tssh (QUIC)"
    cmd = ["tssh", "--udp", "server"]
    # tsshd README: UdpSessionAttach / --attach makes a session attachable.
    killable = (["tssh", "--udp", "--attach", "-oUdpSessionName=work", "server"],) * 2
    udp_blocked = {"UdpProxyMode TCP": ["tssh", "--udp", "-oUdpProxyMode=TCP", "server"]}


class TsshKcp(TsshQuic):
    name = "tssh (KCP)"
    cmd = ["tssh", "--kcp", "server"]
    killable = (["tssh", "--kcp", "--attach", "-oUdpSessionName=work", "server"],) * 2
    udp_blocked = {"UdpProxyMode TCP": ["tssh", "--kcp", "-oUdpProxyMode=TCP", "server"]}


class Et(Tool):
    name = "Eternal Terminal"
    cmd = ["et", "server"]
    killable = (["et", "--name", "work", "server"], ["et", "--attach", "work"])

    def server(self, lab):
        # The shipped config, as its systemd unit runs it, with telemetry off.
        lab.exec("s", "etserver --daemon --cfgfile=/etc/et.cfg --telemetry=false", root=True)
        lab.wait_port(2022)


class Osewa(Tool):
    name = "osewa"
    cmd = ["osewa", "attach", "--new", "server"]
    # A killed client keeps ownership for 30 s, so coming back needs --take.
    killable = (["osewa", "attach", "--new", "server"], ["osewa", "attach", "--take", "server"])
    history = "keeps history in the terminal"

    def client(self, lab):
        lab.exec("c", "install -D /opt/osewa/osewa ~/.local/bin/osewa")  # where install.sh puts it
        lab.exec("c", "osewa login --name server server")
        lab.exec("c", "osewa set auto-update off; osewa ls server")
        lab.exec("s", "~/.local/bin/osewa set auto-update off")


class Koh(Tool):
    name = "koh"
    cmd = ["koh", "connect", "server", "--session", "s@N@"]
    killable = (["koh", "connect", "server", "--session", "work"],) * 2
    # Without UDP koh depends on iroh's public relays: `koh serve` has no
    # option for a relay of one's own, so that cannot be tried in here.
    history = "draws on the alternate screen"

    def server(self, lab):
        lab.exec("s", "koh id server >/tmp/koh.id")
        cid = lab.exec("c", "koh id").strip().split()[-1]
        lab.exec("s", f"echo 'laptop {cid}' >>~/.config/koh/clients")
        lab.spawn("s", "koh serve --direct 0.0.0.0:7373 --no-relay >/tmp/koh.log 2>&1")

    def client(self, lab):
        sid = lab.exec("s", "cat /tmp/koh.id").strip().split()[-1]
        lab.exec("c", f"echo 'server {sid} direct=10.9.0.2:7373' >>~/.config/koh/servers")
        lab.exec("c", "for i in 1 2 3 4 5 6 7 8; do koh sessions server && exit 0; sleep 0.5; done; exit 1")


TOOLS = {
    "local": Local,
    "ssh": Ssh,
    "mosh": Mosh,
    "mosh-rs": MoshRs,
    "mosh-rs-sb": MoshRsScrollback,
    "tssh-quic": TsshQuic,
    "tssh-kcp": TsshKcp,
    "et": Et,
    "osewa": Osewa,
    "koh": Koh,
}


def add_build(name, folder):
    """Another build of mosh-rs beside the main one, for before and after."""
    for key in ("mosh-rs", "mosh-rs-sb"):
        old = TOOLS[key]
        TOOLS[f"{key}:{name}"] = type(old.__name__, (old,), dict(name=f"{old.name} [{name}]", build=folder))
