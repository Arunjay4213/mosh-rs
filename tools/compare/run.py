#!/usr/bin/env python3
"""Compares mosh-rs with other remote shells. See README.md.

    tools/compare/run.py                 everything (about an hour)
    tools/compare/run.py --short         a few minutes, one repeat
    tools/compare/run.py --mosh-rs DIR   another build of mosh-rs

Each job is one tool on one network in containers of its own. Raw samples go
to results/NAME/raw.jsonl as they are taken, the report to report.md.
"""
import argparse
import concurrent.futures as cf
import fcntl
import json
import os
import random
import subprocess
import sys
import threading
import time
import traceback

sys.dont_write_bytecode = True
sys.path.insert(1, os.path.join(os.path.dirname(os.path.abspath(__file__)), "inner"))
import report
from lab import HERE, IMAGE, NETS, Lab, sh, sweep
from lines import text as line_text
from tools import TOOLS, add_build

REPO = os.path.dirname(os.path.dirname(HERE))
LINES = 5000
FLOOD = 1_000_000  # bytes per second


def connects(lab, net, a):
    for _ in range(a.connects):
        e = lab.drive("connect", lab.argv(), limit=150)["connect"]
        yield "connect", dict(secs=e["secs"], tail=e["tail"])


def echo(lab, net, a, flood):
    log = f"/tmp/app-{flood}.log"
    p = lab.driver("echo", lab.argv(), flood=flood, log=log, keys=a.keys, secs=a.echo_secs, seed=a.seed)
    ev, sent = {}, {}
    for line in p.stdout:
        e = json.loads(line)
        ev[e["ev"]] = e
        if e["ev"] in ("go", "stop"):
            sent[e["ev"]] = (*lab.sent(), *lab.sent("packets"))
    p.wait()
    if "keys" not in ev:
        yield "echo", dict(flood=flood, error=ev.get("error", {}).get("tail") or p.stderr.read()[-500:])
        return
    yield "echo", dict(flood=flood, keys=ev["keys"]["keys"], alive=ev["keys"]["alive"],
                       secs=ev["stop"]["t"] - ev["go"]["t"],
                       **{k: [sent["stop"][i] - sent["go"][i] for i in ij] for k, ij in (("bytes", (0, 1)), ("packets", (2, 3)))})


def event(lab, net, a, kind):
    """The client's address changes, or nothing gets through for a.outage
    seconds. `move-watching` is an address change while the user only looks."""
    log = f"/tmp/app-{kind}.log"
    p = lab.driver("event", lab.argv(), log=log, cap=a.cap, watch=int(kind == "move-watching"))
    ev = {}
    for line in p.stdout:
        e = json.loads(line)
        ev[e["ev"]] = e
        if e["ev"] == "ready":
            # Tools look for a dead network every few seconds. A fixed delay
            # would meet each of them at the same moment in every repeat, so
            # it differs by repeat, and is the same for every tool.
            # In "move" the typing decides, and the driver types from 0 to 5 s.
            extra = random.Random(a.seed).uniform(0, 10)
            time.sleep(3 + (extra if kind == "move-watching" else 0))
            if kind == "outage":
                gone = time.monotonic()
                lab.impair(net, extra_loss=100)
                time.sleep(max(0, gone + a.outage + extra - time.monotonic()))
                back = time.monotonic()
                lab.impair(net)
            else:
                gone = back = lab.move()
            print(gone, back, file=p.stdin, flush=True)
    p.wait()
    r = ev.get("recovery")
    if not r:
        yield kind, dict(error=ev.get("error", {}).get("tail") or p.stderr.read()[-500:])
        return
    time.sleep(1)
    got = lab.exec("s", f"cat {log}", check=False)
    got = "".join(chr(int(x.split()[1])) for x in got.splitlines() if len(x.split()) == 2)
    yield kind, dict(secs=r["secs"], cap=a.cap, died=r["died"] and r["died"] - r["gone"], tail=r["tail"],
                     typed=r["typed"], arrived=got)


def udp_blocked(lab, net, a):
    lab.block_udp()
    for label, argv in {"as installed": None, **lab.tool.udp_blocked}.items():
        e = lab.drive("connect", lab.argv(argv), limit=45)["connect"]
        yield "udp-blocked", dict(how=label, secs=e["secs"], tail=e["tail"])


def killed(lab, net, a):
    k = lab.tool.killable
    if k is None:
        yield "killed", dict(same=False, why=lab.tool.why_not)
        return
    e = lab.drive("kill", k[0], resume=json.dumps(k[1]))
    e = e.get("resume") or e["error"]
    yield "killed", dict(same=e.get("same", False), redraw=e.get("redraw"), tail=e["tail"])


def scrollback(lab, net, a, move):
    """N numbered lines through the tool in a tmux pane, which stands in for
    the user's terminal: how many end up in the pane's history, and when?"""
    # The tool must not think that it runs inside a user's tmux.
    cmd = "env -u TMUX -u TMUX_PANE " + " ".join(f"'{x}'" for x in lab.argv())
    tm = "tmux -L cmp "
    lab.exec("c", f"{tm} -f /dev/null new -d -x 100 -y 30 'sleep 1000' \\; set -g history-limit 200000 \\; "
                  f"set -g default-terminal screen-256color \\; new-window -n t {json.dumps(cmd)}")

    def screen():
        return lab.exec("c", f"{tm} capture-pane -p -J -S - -E - -t t", check=False)

    end = time.monotonic() + 60
    while "\u28ff" not in screen() and time.monotonic() < end:
        time.sleep(0.3)
    start = time.monotonic()
    lab.exec("c", f"{tm} send-keys -t t 'python3 /bench/lines.py {LINES} {20 if move else 0}' Enter", check=False)
    if move:
        time.sleep(8)
        lab.move()
    seen, changed, done = [], time.monotonic(), None
    # Until every line is there, or nothing has been added for 15 s.
    while time.monotonic() - changed < (15 if done else 60) and len(set(seen)) < LINES:
        time.sleep(0.3)
        text, now = screen(), time.monotonic()
        lines = [l.rstrip() for l in text.splitlines()]
        new = [int(l[1:7]) for l in lines if l[1:7].isdigit() and l == line_text(int(l[1:7]))]
        if len(new) != len(seen):
            seen, changed = new, now
        if done is None and "ALL-PRINTED" in lines:
            done = now - start
    yield "scrollback", dict(move=move, lines=LINES, kept=len(set(seen)), repeats=len(seen) - len(set(seen)),
                             backwards=sum(y <= x for x, y in zip(seen, seen[1:])),
                             end_seen=done, secs=changed - start, tail=None if done else screen()[-400:])


def memory(lab, net, a):
    """What sessions add to the memory of both machines, without the user's
    own shell: one idle, five idle, one that printed LINES lines. Then the
    bytes an idle one sends. Memory is [client resident, client anonymous,
    server resident, server anonymous] in kB."""
    skip = {"bash", "sleep", "docker-init", "python3"}

    def total():
        ps = {r: [p for p in lab.memory(r) if p[0] not in skip] for r in "cs"}
        return [sum(p[i] for p in ps[r]) for r in "cs" for i in (1, 2)]

    def held(n, after=""):
        p = lab.driver("hold", [lab.argv() for _ in range(n)], after=after)
        ok = json.loads(p.stdout.readline())["ok"]
        time.sleep(6)
        now = total()
        sent = [0, 0]
        if n > 1:
            s0, t0 = lab.sent(), time.monotonic()
            time.sleep(a.idle_secs)
            sent = [(y - x) / n / (time.monotonic() - t0) * 60 for x, y in zip(s0, lab.sent())]
        p.communicate("")
        time.sleep(4)
        return ok, now, sent

    base = total()
    ok1, one, _ = held(1)
    # The next ones are counted from what is running now: some tools keep a
    # killed client's session.
    before = total()
    ok5, five, sent = held(5)
    before2 = total()
    okp, printed, _ = held(1, f"python3 /bench/lines.py {LINES}")
    less = lambda x, y, n=1: [(p - q) / n for p, q in zip(x, y)]
    yield "memory", dict(ok=ok1 + ok5 + okp, daemon_kb=base, one_kb=less(one, base), each_of_5_kb=less(five, before, 5),
                         printed_kb=less(printed, before2), idle_bytes_per_min=sent)


JOBS = {
    # name: ({network: repeats}, steps). More repeats where luck decides: loss,
    # and where in its cycle a tool is when the network goes or comes back.
    "connect": ({"clean": 3, "100ms": 3, "slow": 3, "100ms-5%": 5, "300ms-20%": 8}, [connects]),
    "echo": ({"clean": 3, "100ms": 3, "slow": 3, "100ms-5%": 5, "300ms-20%": 6}, [lambda *x: echo(*x, 0)]),
    "echo-flood": ({"clean": 3, "100ms": 5, "slow": 3, "narrow": 3, "100ms-5%": 5, "300ms-20%": 5}, [lambda *x: echo(*x, FLOOD)]),
    "move": ({"100ms": 5, "300ms-20%": 8}, [lambda *x: event(*x, "move")]),
    "move-watching": ({"100ms": 8}, [lambda *x: event(*x, "move-watching")]),
    "outage": ({"100ms": 8, "300ms-20%": 8}, [lambda *x: event(*x, "outage")]),
    "udp-blocked": ({"100ms": 2}, [udp_blocked]),
    "killed": ({"100ms": 3}, [killed]),
    "scrollback": ({"clean": 5, "100ms-5%": 5}, [lambda *x: scrollback(*x, False)]),
    "scrollback-move": ({"100ms": 3}, [lambda *x: scrollback(*x, True)]),
    "memory": ({"clean": 3}, [memory]),
}
# Not in the full run; `--jobs scrollback --nets narrow` asks for them.
EXTRA = {"scrollback": {"narrow": 3, "300ms-20%": 3}, "echo": {"narrow": 3}}
SHORT = {"connect": ("100ms-5%", "slow"), "echo": ("100ms-5%", "slow"), "echo-flood": ("100ms-5%", "slow"),
         "scrollback": ("clean",), "memory": ("clean",)}  # others: 100ms


def labs_per_cpu(kind, net):
    """Most jobs wait for a slow network or for a timer, so many can run at
    the same time. Heavy output needs CPU: with three labs per CPU osewa
    answered in 354 ms and not in 101. Without network delay the numbers are
    CPU time and nothing else."""
    return 1 if kind in ("echo-flood", "scrollback") or net == "clean" and kind != "memory" else 3


def job(kind, key, net, rep, a, out):
    tool = TOOLS[key]()
    a = argparse.Namespace(**vars(a), seed=rep + 1)
    base = dict(job=kind, tool=key, net=net, rep=rep)
    t0 = time.time()
    try:
        with Lab(tool, net, a.mosh_rs) as lab:
            for step in JOBS[kind][1]:
                for what, sample in step(lab, net, a):
                    out(dict(base, what=what, load=os.getloadavg()[0], at=time.time(), **sample))
    except Exception:
        out(dict(base, what="harness-error", error=traceback.format_exc()[-1500:], at=time.time()))
    return f"{kind:15} {key:10} {net:10} rep {rep}  {time.time() - t0:5.0f} s"


def versions(a):
    ask = ("mosh --version | head -1; tssh --version; tsshd --version; et --version; /opt/osewa/osewa version; koh --version; "
           "ssh -V 2>&1; tmux -V; /opt/mosh-rs/mosh --version | head -1")
    return sh("docker", "run", "--rm", "--network", "none", "-v", f"{a.mosh_rs}:/opt/mosh-rs:ro", IMAGE, "bash", "-c", ask).splitlines()


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--short", action="store_true", help="one repeat, fewer networks and keys")
    p.add_argument("--mosh-rs", metavar="DIR", help="directory with mosh, mosh-client and mosh-server "
                   "(default: builds this tree's static release)")
    p.add_argument("--label", default="", help="what that build is, for the report")
    p.add_argument("--build", action="append", default=[], metavar="NAME=DIR",
                   help="another build of mosh-rs, measured at the same time as mosh-rs:NAME")
    p.add_argument("--tools", help=f"of {','.join(TOOLS)}")
    p.add_argument("--nets", help=f"of {','.join(NETS)}")
    p.add_argument("--jobs", help=f"of {','.join(JOBS)}")
    p.add_argument("--reps", type=int, help="at most this many repeats of anything")
    p.add_argument("--rounds", type=int, help="spread the repeats over this many holds of the lock (default 5)")
    p.add_argument("--parallel", type=int, help="labs at the same time at most (default: three per CPU; jobs that need CPU always get fewer)")
    p.add_argument("--out", help="results directory")
    p.add_argument("--lock", default="/tmp/mosh-heavy.lock", help="held while measuring, released between rounds")
    a = p.parse_args()
    s = a.short
    a.parallel = a.parallel or 3 * os.cpu_count()
    a.reps = a.reps or (1 if s else 99)
    a.rounds = a.rounds or (1 if s else 5)
    a.connects, a.keys, a.echo_secs = (2, 36, 40) if s else (3, 72, 60)
    a.outage, a.cap, a.idle_secs = (15, 45, 20) if s else (60, 120, 60)
    nets = a.nets.split(",") if a.nets else list(NETS)
    kinds = a.jobs.split(",") if a.jobs else list(JOBS)
    builds = {b.split("=", 1)[0]: os.path.abspath(b.split("=", 1)[1]) for b in a.build}
    for b in builds.items():
        add_build(*b)
    keys = a.tools.split(",") if a.tools else list(TOOLS)

    if a.mosh_rs:
        a.mosh_rs = os.path.abspath(a.mosh_rs)
    else:
        target = f"{os.uname().machine}-unknown-linux-musl"
        env = dict(os.environ, PATH=f"{os.path.expanduser('~/.cargo/bin')}:{os.environ['PATH']}")
        subprocess.run(["cargo", "build", "-j3", "--release", "-p", "mosh", "--target", target], cwd=REPO, env=env, check=True)
        a.mosh_rs = f"{REPO}/target/{target}/release"
    empty = f"{HERE}/inner"  # the build needs nothing from the tree but the Dockerfile
    subprocess.run(["docker", "build", "-q", "-t", IMAGE, "-f", f"{HERE}/Dockerfile", empty], check=True)
    sweep()
    subprocess.run(["sudo", "-n", "modprobe", "-a", "sch_netem", "sch_tbf"], check=True)

    plan = []  # (job, tool, network, repeats)
    for k in kinds:
        for n, reps in (JOBS[k][0] | (EXTRA.get(k, {}) if a.nets else {})).items():
            if n in nets and (not s or a.nets or n in SHORT.get(k, ("100ms",))):
                # "local" shows how exact the harness is, under the same load.
                plan += [(k, t, n, min(reps, a.reps)) for t in keys if t != "local" or k.startswith("echo")]
    total = sum(p[3] for p in plan)

    name = a.out or f"{HERE}/results/{time.strftime('%Y-%m-%d-%H%M')}{'-short' if s else ''}"
    os.makedirs(name, exist_ok=True)
    head = dict(what="header", command=" ".join(sys.argv), label=a.label, short=s, plan=plan, builds=builds, parallel=a.parallel,
                outage=a.outage, cap=a.cap, keys=a.keys, flood=FLOOD, lines=LINES,
                commit=sh("git", "-C", REPO, "describe", "--always", "--dirty", "--abbrev=10").strip(),
                kernel=" ".join(os.uname()[i] for i in (0, 2, 4)), cpus=os.cpu_count(), versions=versions(a), at=time.time())
    raw = open(f"{name}/raw.jsonl", "a", buffering=1)
    mutex = threading.Lock()

    def out(d):
        with mutex:
            raw.write(json.dumps(d) + "\n")

    out(head)
    count, held = 0, 0  # seconds with the lock
    lock = open(a.lock, "a")
    for number in range(a.rounds):
        # Counting on from cell to cell makes the rounds equally long.
        cells = list(dict.fromkeys((k, n) for k, t, n, reps in plan))
        todo = [(k, t, n, r) for k, t, n, reps in plan for r in range(reps) if (r + cells.index((k, n))) % a.rounds == number]
        # Mixed, so that no tool always runs beside the same others, but the
        # long ones first, so that the machine is not left waiting for one.
        random.Random(number).shuffle(todo)
        todo.sort(key=lambda j: j[0] not in ("outage", "memory") and j[2] != "300ms-20%")
        fcntl.flock(lock, fcntl.LOCK_EX)
        start = time.time()
        try:
            for density in (3, 1):
                group = [j for j in todo if labs_per_cpu(j[0], j[2]) == density]
                with cf.ThreadPoolExecutor(min(a.parallel, density * os.cpu_count())) as ex:
                    for f in cf.as_completed([ex.submit(job, *j, a, out) for j in group]):
                        count += 1
                        print(f"[{count}/{total}, {(held + time.time() - start) / 60:.0f} min] {f.result()}  load {os.getloadavg()[0]:.1f}", flush=True)
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)
            held += time.time() - start
        time.sleep(1)
    report.write(name)
    print(f"{name}/report.md")


if __name__ == "__main__":
    main()
