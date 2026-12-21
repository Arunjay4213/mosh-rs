#!/usr/bin/env python3
"""The user and their terminal, inside the client container.

Runs a remote shell program on a pty, answers the questions programs ask a
terminal, types, and notes when things appear. Prints one JSON object per
line. All times are CLOCK_MONOTONIC seconds, which every container on the
machine shares.
"""
import argparse, codecs, fcntl, json, os, pty, random, re, select, signal, struct, sys, termios, time

import app_consts as C

PROMPT = "\u28ff"

ESC = re.compile(
    r"\x1b(?:\[[0-?]*[ -/]*[@-~]|[\]PX^_].*?(?:\x07|\x1b\\)|[ -/]+[0-~]|[0-OQ-WYZ`-~\\=>])", re.S)
OPEN = re.compile(r"\x1b(?:\[[0-?]*[ -/]*|[\]PX^_](?:(?!\x07|\x1b\\).)*|[ -/]*)$", re.S)

def say(**kw):
    print(json.dumps(kw), flush=True)

class Term:
    """A pty with a program on it, read as a stream of printable text."""

    def __init__(self, argv, rows=24, cols=80):
        self.spawned = time.monotonic()
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            os.environ["TERM"] = "xterm-256color"
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            try:
                os.execvp(argv[0], argv)
            finally:
                os._exit(127)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        self.dec = codecs.getincrementaldecoder("utf-8")("replace")
        self.rest = ""
        self.raw = ""  # everything, for error reports
        self.text = ""  # printable text since the last take()
        self.alive = True
        self.nbytes = 0

    def send(self, s):
        if self.alive:
            try:
                os.write(self.fd, s.encode())
            except OSError:
                self.alive = False

    def answer(self, seq):
        """What a plain xterm would say to a query."""
        if seq in ("\x1b[c", "\x1b[0c"):
            self.send("\x1b[?62;22c")
        elif seq in ("\x1b[>c", "\x1b[>0c"):
            self.send("\x1b[>41;390;0c")
        elif seq == "\x1b[5n":
            self.send("\x1b[0n")
        elif seq == "\x1b[6n":
            self.send("\x1b[1;1R")
        elif seq.startswith(("\x1b]10;?", "\x1b]11;?")):
            self.send(seq[:5] + "rgb:%s\x1b\\" % ("ffff/ffff/ffff" if seq[3] == "0" else "0000/0000/0000"))

    def pump(self, until):
        """Reads until something printable arrives or the time `until`.
        Returns (time, text)."""
        while self.alive:
            left = until - time.monotonic()
            if left <= 0:
                return time.monotonic(), ""
            r, _, _ = select.select([self.fd], [], [], left)
            if not r:
                continue
            now = time.monotonic()
            try:
                data = os.read(self.fd, 65536)
            except OSError:
                data = b""
            if not data:
                self.alive = False
                break
            self.nbytes += len(data)
            s = self.rest + self.dec.decode(data)
            m = OPEN.search(s, max(0, s.rfind("\x1b")))
            self.rest = m.group(0) if m else ""
            if m:
                s = s[: m.start()]
            self.raw = (self.raw + s)[-4000:]
            for q in ESC.findall(s) if "\x1b" in s else ():
                if q[-1] in "cn" or "?" in q[:6]:
                    self.answer(q)
            out = ESC.sub("", s)
            if out:
                return now, out
        return time.monotonic(), ""

    def wait_for(self, what, limit):
        """Time when `what` showed up in the text, or None."""
        end, seen = time.monotonic() + limit, ""
        while self.alive and time.monotonic() < end:
            t, s = self.pump(end)
            seen = (seen + s)[-3000:]
            if what in seen:
                return t
        return None

    def status(self):
        pid, st = os.waitpid(self.pid, os.WNOHANG)
        return None if pid == 0 else os.waitstatus_to_exitcode(st)

    def kill(self):
        """SIGKILL to the client and everything it started."""
        for p in tree(self.pid)[::-1]:
            try:
                os.kill(p, signal.SIGKILL)
            except ProcessLookupError:
                pass
        try:
            os.waitpid(self.pid, 0)
        except ChildProcessError:
            pass
        os.close(self.fd)
        self.alive = False

    def tail(self):
        return ESC.sub("", self.raw)[-600:]

def tree(pid):
    kids = {}
    for d in os.listdir("/proc"):
        if d.isdigit():
            try:
                kids.setdefault(int(open(f"/proc/{d}/stat").read().rsplit(")", 1)[1].split()[1]), []).append(int(d))
            except OSError:
                pass
    out, todo = [], [pid]
    while todo:
        p = todo.pop()
        out.append(p)
        todo += kids.get(p, [])
    return out

def connect(argv, limit, tries=1):
    """A session, or None in place of the time it took to open."""
    while tries > 1:
        t, took = connect(argv, limit)
        if took is not None:
            return t, took
        t.kill()
        tries -= 1
    t = Term(argv)
    at = t.wait_for(PROMPT, limit)
    return t, None if at is None else at - t.spawned

def finish(t):
    """Leaves the way a user does, then makes sure."""
    t.send("exit\r")
    end = time.monotonic() + 3
    while t.alive and time.monotonic() < end:
        t.pump(end)
    t.kill()

class Typist:
    """Types keys at the app and matches what appears to them."""

    def __init__(self, term):
        self.term = term
        self.keys = []  # [char, sent, letter seen, answered]
        self.acked = 0
        self.line = 0  # index of the first key of this input line
        self.rune, self.ticks = None, []  # last clock rune; when each new one came

    def type(self, ch):
        self.keys.append([ch, time.monotonic(), None, None])
        self.term.send(ch)
        if ch == "\r":
            self.line = len(self.keys)

    def look(self, until):
        while self.term.alive and time.monotonic() < until:
            t, s = self.term.pump(until)
            for c in s:
                o = ord(c)
                if C.BASE <= o < C.BASE + C.SPAN:
                    n = self.acked + (o - C.BASE - self.acked) % C.SPAN
                    if n <= len(self.keys):
                        for k in self.keys[self.acked : n]:
                            k[3] = t
                        self.acked = n
                elif C.TICK <= o < C.TICK + C.TICKS:
                    if c != self.rune:
                        self.rune = c
                        self.ticks.append(t)
                # Until the line's Enter is answered, output on its way can
                # still redraw the line before, with the same letters.
                elif c in C.LETTERS and self.acked >= self.line:
                    for k in self.keys[self.line :]:
                        if k[0] == c and k[2] is None:
                            k[2] = t
                            break

def start_app(term, flood, log, more=""):
    term.send(f"python3 /bench/app.py --flood {flood} --log {log} {more}\r")
    return term.wait_for(C.START, 60)

def cmd_connect(a, argv):
    t, took = connect(argv, a.limit)
    say(ev="connect", secs=took, status=t.status(), tail=None if took else t.tail())
    if took:
        finish(t)
    else:
        t.kill()

def cmd_echo(a, argv):
    rng = random.Random(a.seed)
    # On a bad network opening can fail; "connect" is what measures that.
    t, took = connect(argv, 150, tries=5)
    if took is None or start_app(t, a.flood, a.log) is None:
        say(ev="error", what="no session", tail=t.tail())
        return t.kill()
    ty = Typist(t)
    ty.type("\r")  # starts the output, not measured
    ty.look(time.monotonic() + (4 if a.flood else 1))
    first = len(ty.keys)
    say(ev="go", t=time.monotonic(), nbytes=t.nbytes)
    end = time.monotonic() + a.secs
    done = 0

    def settle():
        give_up = time.monotonic() + 30
        while ty.acked < len(ty.keys) and time.monotonic() < give_up and t.alive:
            ty.look(min(give_up, time.monotonic() + 0.05))

    while done < a.keys and time.monotonic() < end and t.alive:
        for ch in rng.sample(C.LETTERS, len(C.LETTERS)):
            ty.type(ch)
            done += 1
            ty.look(time.monotonic() + rng.uniform(0.12, 0.28))
        # A user finishes the line, looks at it, and starts a new one.
        settle()
        ty.type("\r")
        settle()
        ty.look(time.monotonic() + 0.3)
    say(ev="stop", t=time.monotonic(), nbytes=t.nbytes)
    ks = [k for k in ty.keys[first:] if k[0] != "\r"]
    say(ev="keys", keys=[[k[1], k[2], k[3]] for k in ks], alive=t.alive)
    t.kill()

def cmd_event(a, argv):
    """Watches a program that changes its screen ten times a second while the
    network goes away and comes back, and notes when the screen moves again.

    The user types for 2 s after the network goes (not with --watch), then
    waits, as people do; once the screen moves they type a little more.
    One line on stdin: `GONE BACK`, the times of the event."""
    # On a bad network opening can fail; "connect" is what measures that.
    t, took = connect(argv, 150, tries=5)
    if took is None or start_app(t, 0, a.log, "--tick") is None:
        say(ev="error", what="no session", tail=t.tail())
        return t.kill()
    ty, i = Typist(t), 0

    def type_for(secs):
        nonlocal i
        end = time.monotonic() + secs
        while time.monotonic() < end and t.alive:
            if not a.watch:
                ty.type(C.LETTERS[i % 19] if i % 19 < 18 else "\r")
                i += 1
            ty.look(min(end, time.monotonic() + 0.25))

    type_for(2)
    say(ev="ready")
    type_for(3 + 2)  # run.py cuts the network 3 s after "ready"
    os.set_blocking(0, False)
    gone = back = recovered = None
    limit = time.monotonic() + 600
    while time.monotonic() < limit and t.alive and recovered is None:
        ty.look(time.monotonic() + 0.02)
        if back is None:
            try:
                line = os.read(0, 4096)
            except BlockingIOError:
                line = b""
            if line:
                gone, back = map(float, line.split())
                limit = back + a.cap
        if back:
            # Nothing crosses the network faster than this, so anything
            # later than that is news from the server.
            seen = [x for x in (*ty.ticks, *(k[3] for k in ty.keys)) if x and x >= back + 0.02]
            if seen:
                recovered = min(seen) - back
    died = None if t.alive else time.monotonic()
    if recovered is not None:
        a.watch = False
        ty.look(time.monotonic() + 1)
        type_for(1.5)
        end = time.monotonic() + 10
        while ty.acked < len(ty.keys) and time.monotonic() < end and t.alive:
            ty.look(time.monotonic() + 0.05)
    say(ev="recovery", secs=recovered, gone=gone, died=died, status=t.status(),
        tail=None if recovered else t.tail(), typed="".join(k[0] for k in ty.keys))
    t.kill()

def shell_pid(t):
    mark = "%06d" % random.randrange(10**6)
    t.send(f"echo P{mark[:3]}''{mark[3:]}=$$=\r")
    end, seen = time.monotonic() + 20, ""
    while time.monotonic() < end and t.alive:
        seen += t.pump(end)[1]
        m = re.search(f"P{mark}=(\\d+)=", seen)
        if m:
            return int(m.group(1))
    return None

def cmd_kill(a, argv):
    """Is the same shell there after the client got SIGKILL?"""
    resume = json.loads(a.resume)
    t, took = connect(argv, 150)
    if took is None:
        say(ev="error", what="no session", tail=t.tail())
        return t.kill()
    before = shell_pid(t)
    t.send("echo STAYS-ON-SCREEN\r")
    t.pump(time.monotonic() + 1)
    t.wait_for("STAYS-ON-SCREEN", 3)
    t.kill()
    time.sleep(3)
    t = Term(resume)
    redraw = t.wait_for("STAYS-ON-SCREEN", 15)
    back = None if redraw is None else redraw - t.spawned
    after = shell_pid(t)
    say(ev="resume", before=before, after=after, same=before is not None and before == after,
        redraw=back, status=t.status(), tail=t.tail())
    t.kill()

def cmd_hold(a, argvs):
    """Opens sessions, runs --after in each, and leaves them idle until
    stdin closes."""
    ts = [connect(v, 60) for v in argvs]
    ok = [x[1] is not None for x in ts]
    if a.after:
        for t, _ in ts:
            t.send(a.after + "\r")
        ok = [t.wait_for("ALL-PRINTED", 60) is not None for t, _ in ts]
    say(ev="open", ok=ok)
    fds = {x[0].fd: x[0] for x in ts}
    while True:
        r, _, _ = select.select([0, *fds], [], [])
        if 0 in r:
            break
        for fd in r:
            fds[fd].pump(time.monotonic() + 0.001)
            if not fds[fd].alive:
                del fds[fd]
    for x in ts:
        finish(x[0])

def main():
    p = argparse.ArgumentParser()
    p.add_argument("cmd")
    p.add_argument("--limit", type=float, default=60)
    p.add_argument("--flood", type=int, default=0)
    p.add_argument("--keys", type=int, default=72)
    p.add_argument("--secs", type=float, default=60)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--watch", type=int, default=0)
    p.add_argument("--cap", type=float, default=60)
    p.add_argument("--log", default="/tmp/app.log")
    p.add_argument("--after")
    p.add_argument("--resume")
    p.add_argument("argv", help="JSON list (hold: a list of lists)")
    a = p.parse_args()
    globals()["cmd_" + a.cmd](a, json.loads(a.argv))

main()
