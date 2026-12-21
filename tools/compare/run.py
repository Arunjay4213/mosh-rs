#!/usr/bin/env python3
"""Compares mosh-rs with other remote shells. See README.md.

    tools/compare/run.py                 everything (about an hour and a half)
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
from tools import TOOLS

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
            sent[e["ev"]] = lab.sent()
    p.wait()
    if "keys" not in ev:
        yield "echo", dict(flood=flood, error=ev.get("error", {}).get("tail") or p.stderr.read()[-500:])
        return
    yield "echo", dict(flood=flood, keys=ev["keys"]["keys"], alive=ev["keys"]["alive"],
                       secs=ev["stop"]["t"] - ev["go"]["t"],
                       bytes=[b - a_ for a_, b in zip(sent["go"], sent["stop"])])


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
            time.sleep(3)
            if kind == "outage":
                gone = time.monotonic()
                lab.impair(net, extra_loss=100)
                time.sleep(max(0, gone + a.outage - time.monotonic()))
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
    # name: (networks or None for all chosen, steps)
    "speed": (None, [connects, lambda *x: echo(*x, 0), lambda *x: echo(*x, FLOOD)]),
    "move": (("100ms", "300ms-20%"), [lambda *x: event(*x, "move")]),
    "move-watching": (("100ms",), [lambda *x: event(*x, "move-watching")]),
    "outage": (("100ms", "300ms-20%"), [lambda *x: event(*x, "outage")]),
    "udp-blocked": (("100ms",), [udp_blocked]),
    "killed": (("100ms",), [killed]),
    "scrollback": (("clean", "100ms-5%"), [lambda *x: scrollback(*x, False)]),
    "scrollback-move": (("100ms",), [lambda *x: scrollback(*x, True)]),
    "memory": (("clean",), [memory]),
}


def job(kind, key, net, rep, a, out):
    tool = TOOLS[key]()
    base = dict(job=kind, tool=key, net=net, rep=rep)
    t0 = time.time()
    try:
        with Lab(tool, net, a.mosh_rs) as lab:
            for step in JOBS[kind][1]:
                a.seed = rep + 1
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
    p.add_argument("--tools", default=",".join(TOOLS))
    p.add_argument("--nets", help=f"of {','.join(NETS)}")
    p.add_argument("--jobs", help=f"of {','.join(JOBS)}")
    p.add_argument("--reps", type=int)
    p.add_argument("--parallel", type=int, help="labs at the same time (default: one per CPU)")
    p.add_argument("--out", help="results directory")
    p.add_argument("--lock", default="/tmp/mosh-heavy.lock", help="held while measuring, released between repeats")
    a = p.parse_args()
    s = a.short
    a.parallel = a.parallel or os.cpu_count()
    a.reps = a.reps or (1 if s else 5)
    a.connects, a.keys, a.echo_secs = (2, 36, 40) if s else (3, 72, 120)
    a.outage, a.cap, a.idle_secs = (15, 45, 20) if s else (60, 120, 60)
    nets = a.nets.split(",") if a.nets else ["100ms-5%", "slow"] if s else list(NETS)
    kinds = a.jobs.split(",") if a.jobs else list(JOBS)
    keys = a.tools.split(",")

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

    name = a.out or f"{HERE}/results/{time.strftime('%Y-%m-%d-%H%M')}{'-short' if s else ''}"
    os.makedirs(name, exist_ok=True)
    head = dict(what="header", command=" ".join(sys.argv), label=a.label, short=s, reps=a.reps, parallel=a.parallel,
                outage=a.outage, cap=a.cap, keys=a.keys, flood=FLOOD, lines=LINES,
                commit=sh("git", "-C", REPO, "describe", "--always", "--dirty", "--abbrev=10").strip(),
                kernel=" ".join(os.uname()[i] for i in (0, 2, 4)), cpus=os.cpu_count(), versions=versions(a), at=time.time())
    raw = open(f"{name}/raw.jsonl", "a", buffering=1)
    mutex = threading.Lock()

    def out(d):
        with mutex:
            raw.write(json.dumps(d) + "\n")

    out(head)
    todo = [[(k, t, n, r) for k in kinds for n in ((JOBS[k][0] or nets) if not s or JOBS[k][0] is None else JOBS[k][0][:1])
             for t in keys if not (t == "local" and k not in ("speed",)) and not (t == "local" and n != "clean")]
            for r in range(a.reps)]
    count, total = 0, sum(map(len, todo))
    lock = open(a.lock, "a")
    for batch in todo:
        # Mixed, so that no tool always runs beside the same others.
        batch.sort(key=lambda j: hash((j[3], j[0], j[2], j[1])))
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            with cf.ThreadPoolExecutor(a.parallel) as ex:
                for f in cf.as_completed([ex.submit(job, *j, a, out) for j in batch]):
                    count += 1
                    print(f"[{count}/{total}] {f.result()}  load {os.getloadavg()[0]:.1f}", flush=True)
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)
        time.sleep(1)
    report.write(name)
    print(f"{name}/report.md")


if __name__ == "__main__":
    main()
