#!/usr/bin/env python3
"""The program a user "types into" on the server during a comparison run.

It keeps an input line at the bottom of the screen and, with --flood, prints
lines above it that scroll off the top into the terminal's history, the way
a build tool or a coding agent does. For key number n the input line gets

  * the letter, the one thing local echo can predict;
  * at its start, a symbol that stands for n, which no client can predict.

So the client side can tell "the user saw the letter" from "the server's
answer arrived" for the same key. Every key is also logged, to check
afterwards that none was lost, doubled or reordered.
"""
import argparse, os, random, select, sys, termios, time, tty

from app_consts import BASE, LETTERS, SPAN, START, TICK, TICKS

KEYS = "".join(LETTERS).encode() + b"\r"

WORDS = "info trace test/unit/parser.rs src/net/ssp/transport.c compiling loading path to file count ratio".split()

def log_line(i, r):
    """Looks like a build or server log and packs like one (about 4 to 1).
    Never holds a letter the user types."""
    s = "%08d %s %s:%d %016o %s %d.%03d ms" % (
        i, r.choice(WORDS), r.choice(WORDS), r.randrange(9999), r.getrandbits(48), r.choice(WORDS),
        r.randrange(99), r.randrange(999))
    return s[:78].encode()

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--flood", type=int, default=0, help="output bytes per second")
    p.add_argument("--tick", action="store_true", help="draw a changing rune every 0.1 s")
    p.add_argument("--log", required=True)
    a = p.parse_args()
    log = open(a.log, "w", buffering=1)
    old = termios.tcgetattr(0)
    tty.setraw(0)
    os.set_blocking(1, False)
    out = bytearray(("\x1b[2J\x1b[24;1H%s " % START).encode())
    n, typed, line, t0, printed = 0, "", 0, time.monotonic(), 0
    mark = START
    next_tick, ticks = 0, 0
    rng = random.Random(1)
    quiet = True  # no output until the first key, so the start is the same for all
    try:
        while True:
            now = time.monotonic()
            if a.flood and not quiet and len(out) < 65536:
                due = int((now - t0) * a.flood) - printed
                if due > a.flood:  # held back by the link: do not catch up
                    printed += due - a.flood
                    due = a.flood
                if due >= 100:
                    chunk = bytearray(b"\r\x1b[K")
                    while due > 0 and len(chunk) < 16384:
                        line += 1
                        s = log_line(line, rng) + b"\r\n"
                        chunk += s
                        due -= len(s)
                        printed += len(s)
                    out += chunk + f"{mark} {typed}".encode()
            if a.tick and now >= next_tick:
                next_tick, ticks = now + 0.1, ticks + 1
                out += ("\x1b[22;1H%s\x1b[24;%dH" % (chr(TICK + ticks % TICKS), len(typed) + 3)).encode()
            wait = 0.005 if a.flood else max(0, next_tick - now) if a.tick else None
            r, w, _ = select.select([0], [1] if out else [], [], wait)
            if r:
                data = os.read(0, 4096)
                if not data or b"\x04" in data:
                    return
                for c in data:
                    if c not in KEYS:
                        continue
                    n += 1
                    log.write("%.6f %d\n" % (time.monotonic(), c))
                    if quiet:
                        quiet, t0 = False, time.monotonic()
                    mark = chr(BASE + n % SPAN)
                    if c == 13:
                        typed = ""
                        out += f"\r\x1b[K{mark} ".encode()
                    else:
                        typed += chr(c)
                        out += f"{chr(c)}\r{mark}\x1b[24;{len(typed) + 3}H".encode()
            if w or r:
                try:
                    del out[: os.write(1, out[:65536])]
                except BlockingIOError:
                    pass
    finally:
        os.set_blocking(1, True)
        sys.stdout.write("\x1b[2J\x1b[H")
        sys.stdout.flush()
        termios.tcsetattr(0, termios.TCSANOW, old)

main()
