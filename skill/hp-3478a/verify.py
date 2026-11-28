#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Checks an HP 3478A against the statements in SKILL.md, through a BusCraft adapter on the network.

usage: python3 verify.py HOST [GPIB_ADDRESS]      (default address 1)

HOST is the adapter's name (buscraft-xxxxxx.local, printed by ++id) or IP address.

Sends only F, R, N, Z, T, H, M, K, B, E and S commands. It never sends C, X or W, which touch calibration.
The inputs may be open or connected; only formats, flags and timing are checked, not the measured values.
"""
import re
import socket
import sys
import time

if len(sys.argv) < 2:
    sys.exit(__doc__)
host = sys.argv[1]
addr = int(sys.argv[2]) if len(sys.argv) > 2 else 1
READING = re.compile(r"^[+-][0-9.]{7}E[+-][0-9]$")

sock = socket.create_connection((host, 5025), timeout=5)
failed = 0


def send(line):
    """One line to the adapter. Instrument lines are refused if they contain a calibration command letter."""
    if not line.startswith("++") and any(c in line.upper() for c in "CXW"):
        raise ValueError(f"refusing to send {line!r}: C, X and W touch calibration")
    sock.sendall(line.encode() + b"\n")
    time.sleep(0.05)


def receive(wait=4.0, quiet=0.15):
    """Bytes until the link has been quiet for a moment."""
    out, end = b"", time.time() + wait
    sock.settimeout(quiet)
    while time.time() < end:
        try:
            out += sock.recv(4096)
        except socket.timeout:
            if out:
                break
    return out


def ask(line, wait=4.0):
    receive(0.1, 0.05)                      # drop anything left over
    send(line)
    return receive(wait)


def read():
    return ask("++read").decode(errors="replace").strip()


def status():
    send("B")
    return ask("++read")


def spoll():
    return int(ask("++spoll").strip() or -1)


def check(what, ok, got=""):
    global failed
    failed += not ok
    print(f"{'ok  ' if ok else 'FAIL'}  {what}{'' if ok else f'   got {got!r}'}")


send(f"++addr {addr}")
send("++read_tmo_ms 3000")
send("++clr")
time.sleep(1.5)
send("K")

b = status()
check("five status bytes", len(b) == 5, b.hex(" "))
if len(b) != 5:
    sys.exit("no HP 3478A status reply; stopping")
check("calibration is not enabled (byte 2 bit 5)", not b[1] & 0x20, b.hex(" "))
if b[1] & 0x20:
    sys.exit("CAL ENABLE is on: turn it off before running anything else")
check("after device clear: DC volts, 5½ digits", b[0] >> 5 == 1 and b[0] & 3 == 1, b.hex(" "))
check("after device clear: internal trigger, autorange, autozero", b[1] & 7 == 7, b.hex(" "))
check("after device clear: SRQ mask 0", b[2] == 0, b.hex(" "))
r = read()
check("reading is 11 characters, sign digits E sign digit", bool(READING.match(r)), r)

for f in range(1, 8):
    send(f"F{f}")
    check(f"F{f} selects function {f}", status()[0] >> 5 == f)
for code, index in (("R-2", 1), ("R0", 3), ("R2", 5), ("R7", 5)):
    send("F1" + code)
    check(f"DC volts {code} gives range {index}" + (" (nearest valid)" if code == "R7" else ""),
          status()[0] >> 2 & 7 == index)
for code, bits in (("N3", 3), ("N4", 2), ("N5", 1)):
    send("F1R1" + code)
    check(f"{code} sets digits code {bits}", status()[0] & 3 == bits)
send("Z0")
check("Z0 clears the autozero flag", not status()[1] & 4)
send("Z1T2")
check("T2 sets the external trigger flag", status()[1] & 0x41 == 0x40)

send("F1R1N4Z1T4")
time.sleep(0.3)
check("T4 holds: read times out", "timeout" in read())
send("T3")
t0 = time.time()
r = read()
check("T3 gives one reading", bool(READING.match(r)), r)
check("  within 0.5 s at 4½ digits", time.time() - t0 < 0.5, round(time.time() - t0, 2))
check("  and only one", "timeout" in read())
send("++trg")
check("group execute trigger gives one reading", bool(READING.match(read())))
send("H1")
r = read()
check("H1 measures once", bool(READING.match(r)) and "timeout" in read(), r)
check("H1 leaves DC volts, 4½ digits, autorange, hold", (lambda s: s[0] >> 5 == 1 and s[0] & 3 == 2 and s[1] & 3 == 2)(status()))

send("F1R1N4Z1T4M01K")
send("T3")
time.sleep(0.5)
check("M01: SRQ when a reading is available", ask("++srq").strip() == b"1")
check("  serial poll returns 65", spoll() == 65)
check("  and releases SRQ", ask("++srq").strip() == b"0")
send("M04K")
send("Q9")
time.sleep(0.3)
check("M04: SRQ on a syntax error", ask("++srq").strip() == b"1")
check("  serial poll shows bit 2", spoll() & 4 == 4)
send("M00K")
send("E")
check("E answers 00", ask("++read").strip() == b"00")
send("S")
check("S answers 0 or 1", ask("++read").strip() in (b"0", b"1"))

RANGES = {1: (-2, -1, 0, 1, 2), 2: (-1, 0, 1, 2), 3: (1, 2, 3, 4, 5, 6, 7), 4: (1, 2, 3, 4, 5, 6, 7),
          5: (-1, 0), 6: (-1, 0), 7: (0,)}
send("++clr")
time.sleep(1.5)
send("K")
for f, codes in RANGES.items():             # the checksum of a range is checked when a reading is taken on it
    for code in codes:
        send(f"F{f}R{code}N4Z1T1")
        time.sleep(1.5 if f in (2, 6, 7) else 0.3)
check("calibration memory: no hardware error on any of the 28 ranges (status bit 3)", spoll() & 8 == 0)
send("E")
check("  error register 00", ask("++read").strip() == b"00")

send("F1R1T1N3Z0")
time.sleep(0.5)
read()
sock.settimeout(4)
t0, n = time.time(), 0
for _ in range(50):                         # line by line, without the quiet wait of receive()
    sock.sendall(b"++read\n")
    line = b""
    while not line.endswith(b"\n"):
        line += sock.recv(256)
    n += bool(READING.match(line.decode(errors="replace").strip()))
rate = 50 / (time.time() - t0)
check("free running at 3½ digits, autozero off: 50 readings", n == 50, n)
check(f"  faster than 30 readings/s over this link ({rate:.0f}/s; 66/s at the instrument)", rate > 30, round(rate))

send("K")
send("++clr")
time.sleep(1.2)
send("++loc")
print("all checks passed" if not failed else f"{failed} check(s) failed")
sys.exit(1 if failed else 0)
