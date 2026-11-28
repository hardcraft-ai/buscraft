#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Backs up the calibration memory of an HP 3478A through a BusCraft adapter on the network. Read only.

usage: python3 calram.py HOST [GPIB_ADDRESS] [FILE]      (default address 1, file hp3478a-calram-<date>.bin)

HOST is the adapter's name (buscraft-xxxxxx.local, printed by ++id) or IP address.

If FILE does not exist, the memory is read and written to FILE, with a readable listing next to it (.txt).
If FILE exists, the instrument is compared with it and nothing is written.

Sends T, B, E and the undocumented W (read one memory location). It never sends C or X, which change calibration,
and it stops if the CAL ENABLE switch is on.
"""
import hashlib
import os
import socket
import sys
import time

PASSES = 3
RECORDS = 19                # 13 locations each, starting at address 1: 6 offset, 5 gain, 2 checksum
# Which record belongs to which range comes from community notes, not from our own measurements.
NAMES = ["30 mV DC", "300 mV DC", "3 V DC", "30 V DC", "300 V DC", "(unused)", "AC volts", "30 ohm", "300 ohm",
         "3 kohm", "30 kohm", "300 kohm", "3 Mohm", "30 Mohm", "300 mA DC", "3 A DC", "(unused)", "AC current",
         "(unused)"]

if len(sys.argv) < 2:
    sys.exit(__doc__)
host = sys.argv[1]
addr = int(sys.argv[2]) if len(sys.argv) > 2 else 1
path = sys.argv[3] if len(sys.argv) > 3 else time.strftime("hp3478a-calram-%Y-%m-%d.bin")

sock = socket.create_connection((host, 5025), timeout=5)


def send(data):
    sock.sendall(data + b"\n")


def receive(wait=2.0, quiet=0.15, count=None):
    """Bytes until `count` have arrived, or until the link has been quiet for a moment."""
    out, end = b"", time.time() + wait
    sock.settimeout(wait if count else quiet)
    while time.time() < end and (count is None or len(out) < count):
        try:
            out += sock.recv(4096)
        except socket.timeout:
            if out or count:
                break
    return out


def ask(line, wait=2.0):
    receive(0.1, 0.05)                      # drop anything left over
    send(line)
    return receive(wait)


def status():
    send(b"B")
    return ask(b"++read")


def records(nibbles):
    """(address, name, offset, gain, checksum, valid) for each record."""
    out = []
    for i, name in enumerate(NAMES):
        r = nibbles[1 + 13 * i:14 + 13 * i]
        digits = "".join(f"{n:X}" for n in r)
        valid = sum(r[:11]) + r[11] * 16 + r[12] == 255
        out.append((1 + 13 * i, name, digits[:6], digits[6:11], digits[11:], valid))
    return out


version = ask(b"++ver").decode(errors="replace").strip()
send(b"++addr %d" % addr)
eos = ask(b"++eos").strip() or b"0"
send(b"++eos 0")
send(b"++read_tmo_ms 1000")
before = status()
if len(before) != 5:
    sys.exit(f"no status bytes from the instrument at address {addr}: {before!r}")
if before[1] & 0x20:
    sys.exit("CAL ENABLE is on: turn the front-panel switch off first")
send(b"T4")                                 # hold, so that no reading replaces a reply
time.sleep(0.3)

send(b"++eos 3")                            # W and the address byte only, nothing appended
passes = []
try:
    for n in range(PASSES):
        data = bytearray()
        for a in range(256):
            # ESC makes the adapter pass the next byte as it is; both lines go in one packet
            send(b"W\x1b" + bytes([a]) + b"\n++read")
            r = receive(wait=3.0, count=1)
            if len(r) != 1 or not 0x40 <= r[0] <= 0x4F:
                sys.exit(f"address {a}: unexpected reply {r + receive()!r}, nothing written")
            data.append(r[0])
        passes.append(bytes(data))
        print(f"pass {n + 1}: sha256 {hashlib.sha256(data).hexdigest()[:16]}")
finally:
    send(b"++eos " + eos)

spoll = ask(b"++spoll").decode().strip()
send(b"E")
error = ask(b"++read").decode().strip()
send(b"T1" if before[1] & 0x01 else b"T2" if before[1] & 0x40 else b"T4")
send(b"++loc")

if len(set(passes)) != 1:
    differ = [a for a in range(256) if len({p[a] for p in passes}) > 1]
    sys.exit(f"the passes differ at addresses {differ}: nothing written")
data = passes[0]
nibbles = [b & 0x0F for b in data]
recs = records(nibbles)
valid = sum(r[5] for r in recs)

if os.path.exists(path):
    old = open(path, "rb").read()
    differ = [a for a in range(256) if a >= len(old) or old[a] != data[a]]
    if len(old) != 256 or differ:
        sys.exit(f"DIFFERENT from {path} at addresses {differ}")
    print(f"identical to {path} ({valid}/{RECORDS} record checksums valid)")
    sys.exit(0 if valid == RECORDS else 1)

lines = [f"HP 3478A calibration memory, read {time.strftime('%Y-%m-%d %H:%M:%S')}",
         f"adapter: {version} ({host}), GPIB address {addr}",
         f"{PASSES} identical passes; sha256 of the .bin file {hashlib.sha256(data).hexdigest()}",
         f"status bytes {before.hex(' ')}; serial poll {spoll}; error register {error}",
         "",
         "Memory (address: 16 locations, one hex digit each):"]
for a in range(0, 256, 16):
    lines.append(f"{a:02X}: " + " ".join(f"{n:X}" for n in nibbles[a:a + 16]))
lines += ["", "Records (address, range, offset, gain, checksum):"]
for a, name, offset, gain, checksum, ok in recs:
    lines.append(f"{a:02X}  {name:<11} {offset}  {gain}  {checksum}  {'ok' if ok else 'CHECKSUM BAD'}")
lines += ["", f"{valid}/{RECORDS} record checksums valid"]
text = "\n".join(lines) + "\n"

with open(path, "xb") as f:                 # never overwrites a backup
    f.write(data)
with open(os.path.splitext(path)[0] + ".txt", "w") as f:
    f.write(text)
print(text)
print(f"written to {path}")
sys.exit(0 if valid == RECORDS else 1)
