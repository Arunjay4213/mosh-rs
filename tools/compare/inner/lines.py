#!/usr/bin/env python3
"""Prints N numbered lines, each checkable on its own, then an end marker."""
import hashlib, sys, time

def text(i):
    return "L%06d %s E" % (i, hashlib.md5(b"%d" % i).hexdigest() * 2)

if __name__ == "__main__":
    n, secs = int(sys.argv[1]), float(sys.argv[2]) if len(sys.argv) > 2 else 0
    t0 = time.monotonic()
    for i in range(1, n + 1):
        print(text(i))
        if secs and i % 20 == 0:
            sys.stdout.flush()
            time.sleep(max(0, t0 + secs * i / n - time.monotonic()))
    print("ALL-PRINTED")
