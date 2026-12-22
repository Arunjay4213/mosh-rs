#!/usr/bin/env python3
"""Turns a run's raw.jsonl into report.md.

    tools/compare/report.py results/NAME
"""
import json
import statistics
import sys
from datetime import datetime
from zoneinfo import ZoneInfo

from lab import NETS
from tools import TOOLS, add_build

LATE = 30.0  # a key with no answer by then counts as this, and shows as ">30 s"


def pct(v, p):
    """The p-th percentile, with interpolation (as numpy's default)."""
    v = sorted(v)
    x = (len(v) - 1) * p / 100
    i = int(x)
    return v[i] + (v[min(i + 1, len(v) - 1)] - v[i]) * (x - i)


def ms(s):
    if s >= LATE:
        return f">{LATE:.0f} s"
    return f"{s * 1000:.0f}" if s >= 0.01 else f"{s * 1000:.1f}"


def secs(s):
    return "never" if s is None else f"{s:.2f}"


def table(head, rows):
    return ["| " + " | ".join(head) + " |", "|" + " --- |" * len(head),
            *("| " + " | ".join(map(str, r)) + " |" for r in rows), ""]


class Run:
    def __init__(self, folder):
        rows = [json.loads(l) for l in open(f"{folder}/raw.jsonl")]
        self.head = next(r for r in rows if r["what"] == "header")
        self.rows = [r for r in rows if r["what"] != "header"]
        for b in self.head.get("builds", {}).items():
            add_build(*b)
        # Results from before the plan was recorded have none.
        self.plan = [tuple(p) for p in self.head.get("plan", [])]
        self.tools = [t for t in TOOLS if any(r["tool"] == t for r in self.rows)]
        self.nets = [n for n in NETS if any(r["net"] == n for r in self.rows)]

    def get(self, what, tool, net=None, **eq):
        return [r for r in self.rows if r["what"] == what and r["tool"] == tool and net in (None, r["net"])
                and all(r.get(k) == v for k, v in eq.items())]

    def nets_of(self, what):
        return [n for n in self.nets if any(r["what"] == what and r["net"] == n for r in self.rows)]


def echo_cells(run, tool, net, flood):
    """(seen, answered, share shown early) over all repeats, and each
    repeat's median of `answered` for the spread."""
    rs = [r for r in run.get("echo", tool, net) if bool(r["flood"]) == flood and "keys" in r]
    if not rs:
        return None
    rtt = NETS[net]["rtt"] / 1000
    see, real, early = [], [], 0
    med_see, med_real = [], []
    for r in rs:
        s, a = [], []
        for sent, letter, answer in r["keys"]:
            a.append(min(LATE, answer - sent) if answer else LATE)
            first = min((x for x in (letter, answer) if x), default=None)
            s.append(min(LATE, first - sent) if first else LATE)
            early += s[-1] < 0.9 * rtt
        see += s
        real += a
        med_see.append(statistics.median(s))
        med_real.append(statistics.median(a))
    return dict(see=see, real=real, early=early / len(see), n=len(see), med_see=med_see, med_real=med_real)


def span(v):
    if len(v) == 1:
        return "one repeat"
    return f"{ms(min(v))}-{ms(max(v))}"


def echo_section(run, flood):
    out = []
    if not any(r["what"] == "echo" and bool(r["flood"]) == flood for r in run.rows):
        return ["Not measured in this run.", ""]
    for what, key, med in (("Real round trip: until the server's answer to that key is on the screen (ms)", "real", "med_real"),
                           ("What the user sees: until the letter is on the screen, drawn by the server or by local echo (ms)", "see", "med_see")):
        nets = run.nets_of("echo")
        rows = []
        for t in run.tools:
            row = [TOOLS[t].name]
            for n in nets:
                c = echo_cells(run, t, n, flood)
                if not c:
                    row.append("-" if t == "local" else "failed")
                    continue
                cell = f"**{ms(pct(c[key], 50))}** / {ms(pct(c[key], 95))} ({span(c[med])})"
                if key == "see" and NETS[n]["rtt"] and t != "local":
                    cell += f", {c['early'] * 100:.0f}% early"
                row.append(cell)
            rows.append(row)
        out += [f"{what}. **Median** / 95th percentile (lowest and highest repeat's median)"
                + ("; \"early\" is the share of keys shown before the server could have answered." if key == "see" else "."), "",
                *table(["", *(NETS[n]["text"] for n in nets)], rows)]
    return out


def recovery_section(run, what):
    nets = run.nets_of(what)
    rows = []
    for t in run.tools:
        row = [TOOLS[t].name]
        lost = []
        for n in nets:
            rs = run.get(what, t, n)
            ok = [r for r in rs if "error" not in r]
            if not ok:
                row.append("failed" if rs else "-")
                continue
            v = [r["secs"] for r in ok]
            back = [x for x in v if x is not None]
            cell = f"**{statistics.median(back):.2f}** ({min(back):.2f}-{max(back):.2f})" if back else f"**never** (within {ok[0]['cap']} s)"
            if back and len(back) < len(v):
                cell += f", {len(v) - len(back)} of {len(v)} never"
            row.append(cell)
            lost += [r["typed"] == r["arrived"] for r in ok if r["secs"] is not None]
        if len(row) == 1 or all(c == "-" for c in row[1:]):
            continue
        row.append("-" if not lost else "all arrived once" if all(lost) else f"lost in {lost.count(False)} of {len(lost)}")
        rows.append(row)
    return table(["seconds", *(NETS[n]["text"] for n in nets), "keys typed meanwhile"], rows)


def write(folder):
    run = Run(folder)
    h = run.head
    loads = [r["load"] for r in run.rows if "load" in r]
    errors = [r for r in run.rows if r["what"] == "harness-error" or "error" in r]
    done = {}
    for r in run.rows:
        if r["what"] != "harness-error" and "error" not in r:
            done.setdefault((r["job"], r["tool"], r["net"]), set()).add(r["rep"])
    short = [f"{k} {t} {n}: {len(done.get((k, t, n), ()))} of {reps}" for k, t, n, reps in run.plan if len(done.get((k, t, n), ())) < reps]
    counts = {}
    for (k, _, n), reps in done.items():
        counts.setdefault(k, {}).setdefault(n, set()).add(len(reps))
    counts = "; ".join(f"{k} " + ", ".join(f"{n} {'-'.join(map(str, sorted({min(c), max(c)})))}" for n, c in v.items()) for k, v in counts.items())
    few = max(map(len, done.values())) < 3
    out = ["# mosh-rs compared with other remote shells", "",
           *(["**Preliminary: too few repeats to draw conclusions from.**", ""] if few else []),
           "Generated by `tools/compare/report.py`; how it is measured is in `tools/compare/README.md`.", "",
           f"- Command: `{h['command']}`" + (" (short mode)" if h["short"] else ""),
           f"- Harness commit {h['commit']}" + (f"; mosh-rs build: {h['label']}" if h["label"] else "; mosh-rs built from it"),
           f"- {datetime.fromtimestamp(h['at'], ZoneInfo('America/Chicago')).strftime('%Y-%m-%d %H:%M %Z')}, {h['kernel']}, {h['cpus']} CPUs, "
           f"up to {h['parallel']} labs at a time, load average {min(loads):.1f} to {max(loads):.1f}",
           f"- Repeats, each in new containers: {counts}",
           "- Every planned measurement is there." if run.plan and not short else
           "- **Missing measurements** (done of planned): " + "; ".join(short) if short else "- This run did not record its plan.",
           "- Versions: " + "; ".join(v for v in h["versions"] if v), ""]

    out += ["## From the command to a usable prompt (seconds)", "", "Median (lowest-highest).", ""]
    nets = run.nets_of("connect")
    rows = []
    for t in run.tools:
        row = [TOOLS[t].name]
        for n in nets:
            v = [r["secs"] for r in run.get("connect", t, n)]
            ok = [x for x in v if x is not None]
            cell = f"**{statistics.median(ok):.2f}** ({min(ok):.2f}-{max(ok):.2f})" if ok else "failed" if v else "-"
            if ok and len(ok) < len(v):
                cell += f", {len(v) - len(ok)} of {len(v)} failed"
            row.append(cell)
        rows.append(row)
    out += table(["", *(NETS[n]["text"] for n in nets)], rows)

    out += ["## Typing, nothing else on the screen", "", *echo_section(run, False)]
    out += [f"## Typing while the program prints {h['flood'] / 1e6:.0f} MB/s", "", *echo_section(run, True)]

    out += ["## After the client's address changes", "",
            "Until the screen moves again. The user types for 2 s after the change, then waits.", "", *recovery_section(run, "move")]
    out += ["The same while the user only watches:", "", *recovery_section(run, "move-watching")]
    out += [f"## After {h['outage']} s or more without a network", "", "Until the screen moves again, from the moment packets pass.", "",
            *recovery_section(run, "outage")]

    out += ["## UDP blocked by a firewall (100 ms)", ""]
    rows = []
    for t in run.tools:
        for how in dict.fromkeys(r["how"] for r in run.get("udp-blocked", t)):
            v = [r["secs"] for r in run.get("udp-blocked", t, how=how)]
            ok = [x for x in v if x is not None]
            rows.append([TOOLS[t].name, how, f"yes, {statistics.median(ok):.2f} s" + (f" ({len(ok)} of {len(v)})" if len(ok) < len(v) else "") if ok else "**no**"])
    out += table(["", "configuration", "connects"], rows)

    out += ["## The client is killed (SIGKILL)", ""]
    rows = []
    for t in run.tools:
        rs = run.get("killed", t)
        if rs:
            ok = [r for r in rs if r["same"]]
            red = [r["redraw"] for r in ok if r.get("redraw") is not None]
            rows.append([TOOLS[t].name, f"yes ({len(ok)} of {len(rs)})" if ok else "no: " + rs[0].get("why", "it did not work"),
                         "-" if not ok else f"yes, {statistics.median(red):.2f} s" if red else "no, only what comes next"])
    out += table(["", "same shell again", "earlier screen redrawn"], rows)

    out += [f"## Scrollback: {h['lines']} numbered lines", "",
            "Complete lines in the terminal's own history, in order (median of the repeats, lowest-highest), "
            "and seconds until the last one was there.", ""]
    rows = []
    kinds = [(False, n) for n in run.nets if any(r["what"] == "scrollback" and r["net"] == n and not r["move"] for r in run.rows)]
    kinds += [(True, n) for n in run.nets if any(r["what"] == "scrollback" and r["net"] == n and r["move"] for r in run.rows)]
    for t in run.tools:
        row = [TOOLS[t].name]
        for move, n in kinds:
            rs = run.get("scrollback", t, n, move=move)
            if not rs:
                row.append("-")
                continue
            k = [r["kept"] for r in rs]
            cell = f"**{statistics.median(k):.0f}** ({min(k)}-{max(k)}), {statistics.median(r['secs'] for r in rs):.1f} s"
            bad = sum(r["repeats"] + r["backwards"] > 0 for r in rs)
            row.append(cell + (f", repeated or out of order in {bad} of {len(rs)}" if bad else ""))
        if any(c != "-" for c in row[1:]):
            rows.append(row)
    out += table(["", *(NETS[n]["text"] + (", printed over 20 s, address changes at 8 s" if m else "") for m, n in kinds)], rows)

    out += ["## Memory (MB) and idle traffic", "",
            "Anonymous memory is what a session needs for itself; resident memory also counts program code, which "
            "sessions share. The user's shell is not counted.", ""]
    rows = []
    mb = lambda rs, key, i: f"{statistics.median(r[key][i] for r in rs) / 1000:.1f}"
    for t in run.tools:
        rs = [r for r in run.get("memory", t) if "one_kb" in r and all(r["ok"])]
        if rs:
            rows.append([TOOLS[t].name, *(f"{mb(rs, k, i)} + {mb(rs, k, i + 2)}" for k, i in
                                          (("each_of_5_kb", 1), ("printed_kb", 1), ("one_kb", 0))), mb(rs, "daemon_kb", 2),
                         " + ".join(f"{statistics.median(r['idle_bytes_per_min'][i] for r in rs) / 1000:.1f}" for i in (0, 1))])
    out += table(["client + server", "anonymous, idle", f"anonymous, after {h['lines']} lines", "resident, idle",
                  "server daemons, resident (sshd included)", "idle kB/min, sent by client + server"], rows)

    out += ["## Sent while typing (client + server)", ""]
    nets = run.nets_of("echo")
    if any("packets" in r for r in run.rows):
        rows = [[TOOLS[t].name, *(" + ".join(f"{statistics.median(r['packets'][i] / len(r['keys']) for r in rs):.1f}" for i in (0, 1)) if rs else "-"
                                  for rs in ([r for r in run.get("echo", t, n) if not r["flood"] and "packets" in r] for n in nets))]
                for t in run.tools if t != "local"]
        out += ["Packets per key:", "", *table(["", *(NETS[n]["text"] for n in nets)], rows), "Bytes per key:", ""]
    for flood in (False, True):
        rows = []
        for t in run.tools:
            if t == "local":
                continue
            row = [TOOLS[t].name]
            for n in nets:
                rs = [r for r in run.get("echo", t, n) if bool(r["flood"]) == flood and "keys" in r]
                if flood:
                    row.append(f"{statistics.median(sum(r['bytes']) / r['secs'] for r in rs) / 1000:.0f}" if rs else "failed")
                else:
                    row.append(" + ".join(f"{statistics.median(r['bytes'][i] / len(r['keys']) for r in rs):.0f}" for i in (0, 1)) if rs else "failed")
            rows.append(row)
        out += ([f"While the program prints {h['flood'] / 1e6:.0f} MB/s, kB per second, both directions:", ""] if flood else []) + table(["", *(NETS[n]["text"] for n in nets)], rows)

    if errors:
        out += ["## What failed", "", *(f"- {r['job']} {r['tool']} {r['net']} repeat {r['rep']}: "
                                         f"`{' '.join(str(r.get('error')).split())[-300:]}`" for r in errors), ""]
    open(f"{folder}/report.md", "w").write("\n".join(out))


if __name__ == "__main__":
    write(sys.argv[1])
