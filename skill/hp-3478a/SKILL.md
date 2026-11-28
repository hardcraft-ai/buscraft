---
name: hp-3478a
description: Drive an HP 3478A 5½-digit bench multimeter over GPIB through a BusCraft adapter - set function, range and resolution, take single or continuous readings, use SRQ, decode its status bytes. Use when the instrument on the bus is an HP 3478A, or when an unknown GPIB multimeter ignores *IDN? and answers a read with a number like +1.23456E+0.
---

# HP 3478A multimeter

A 5½-digit multimeter from the early 1980s: DC and AC volts, DC and AC current, 2- and 4-wire ohms. It predates
SCPI. Commands are single letters followed by a number, several can share one line, and there is no `*IDN?`.

**Status: verified on hardware**, one instrument, 2026-11-28 (see [Verification](#verification)). Everything in this
skill was tried on the instrument unless it carries a dagger (†); those items come from the manual and were not
exercised.

## Rules

- **Never send `C` or `X` to the instrument.** `C` starts a calibration step and `X` writes the calibration memory†.
  The constants live in battery-backed memory and cannot be recomputed without calibration standards. Before a
  session, check that the calibration-enable flag in the status bytes is 0 (see [Status bytes](#status-bytes)); if it
  is 1, stop and ask the user to turn the front-panel CAL ENABLE switch off.
- `W` reads the calibration memory and changes nothing. Use it only through [calram.py](calram.py), which sends it
  with the right framing (see [Back up the calibration memory](#back-up-the-calibration-memory)).
- Do not send `*IDN?` or any other SCPI. Every unknown letter sets the syntax error flag.
- Put display text (`D2`, `D3`) last on its line: everything after it up to the line end is text, not commands.
- Leave the instrument in local control when you are done: `++loc`.

## Quick start

Lines starting with `++` are for the adapter; every other line goes to the instrument at the selected address.

```
++addr 1            select the instrument (the address is on the rear switches)
++read_tmo_ms 3000  allow for slow readings (AC at 5½ digits takes 1.1 s)
++clr               known state: DC volts, autorange, 5½ digits, free running
++read              -> +1.11463E+0
```

One reading on demand, with the instrument idle in between:

```
F1R1N5Z1T4          DC volts, 30 V range, 5½ digits, autozero on, trigger hold
T3                  take one reading
++read              -> +00.0000E+0
```

`H1` to `H7` do the same in one command: function 1 to 7, autorange, 4½ digits, one reading, then hold.

## Reading format

Every reading is 11 characters followed by CR LF, with EOI on the LF: sign, six digits with a decimal point, `E`, sign,
one exponent digit. The value is in base units (V, A, Ω).

| Reply | Meaning |
|---|---|
| `+1.11463E+0` | 1.11463 V |
| `+003.156E-3` | 3.156 mV |
| `-00.0200E+0` | −0.02 V at 3½ digits: the digits beyond the resolution are sent as zeros |
| `-0.02160E+3` | −21.60 Ω on the 3 kΩ range: the exponent follows the range, not the value |
| `+9.99999E+9` | Overload (`+9.99990E+9` at 4½ digits). Open 2-wire ohms terminals read this. |

With nothing connected the DC volts ranges up to 3 V drift to volts or overload, while the 30 V and 300 V ranges
read zero. That is the open input, not a fault.

## Commands

| Command | Effect |
|---|---|
| `F1` … `F7` | Function: 1 DC volts, 2 AC volts, 3 ohms 2-wire, 4 ohms 4-wire, 5 DC current, 6 AC current, 7 extended ohms |
| `R-2` … `R7`, `RA` | Range 3×10ⁿ in base units (`R1` = 30 V, `R3` = 3 kΩ, `R-1` = 300 mV or 300 mA). `RA` = autorange. |
| `N3`, `N4`, `N5` | 3½, 4½ or 5½ digits; integration over 0.1, 1 or 10 power line cycles†. Fewer digits are faster and noisier. |
| `Z0`, `Z1` | Autozero off, on. Off is up to twice as fast; the zero is then not corrected between readings†. |
| `T1` | Internal trigger: free running. Each read waits for the next new reading. |
| `T2` | External trigger input†. `++trg` also triggers. |
| `T3` | One reading now, then hold. Send `T3` again for the next one. |
| `T4` | Hold. `++trg` or `T3` takes one reading. |
| `T5` | Like `T3`, but skips the settling delay on AC and on the 3 MΩ and 30 MΩ ranges†. No faster than `T3` on DC volts. |
| `D1` | Normal display |
| `D2text`, `D3text` | Show up to 12 characters on the display† (capitals, digits, punctuation; no lower case). `D3` also stops the display updating, which made readings about 15 % faster at 3½ digits; the display blanks after about ten minutes† until `D1`. |
| `H0` | DC volts, autorange, 4½ digits, hold, no reading |
| `H1` … `H7` | Function 1–7, autorange, 4½ digits, one reading, then hold |
| `Mxx` | SRQ mask, two octal digits (see [Status byte](#status-byte-serial-poll)) |
| `K` | Clear the status byte flags, except reading available |
| `B` | Send five status bytes (binary, no terminator, EOI on the last). Clears the error register†. |
| `E` | Send the error register as two octal digits and CR LF, then clear it†; `00` = no error |
| `S` | Send `1` (front terminals) or `0` (rear†) and CR LF |
| `++clr` | Device clear: self test†, then `F1 RA N5 Z1 T1 D1 M00`, the power-on state. Wait 1.5 s before the next command. |
| `++trg` | Group execute trigger: one reading in `T2` … `T5` |
| `++loc` | Back to front-panel control |

Ranges by function. A range code outside the list is not an error: the instrument silently takes the nearest valid
range, so read the status bytes back if the range matters.

| Function | Valid range codes |
|---|---|
| DC volts | `R-2` 30 mV, `R-1` 300 mV, `R0` 3 V, `R1` 30 V, `R2` 300 V |
| AC volts | `R-1` 300 mV, `R0` 3 V, `R1` 30 V, `R2` 300 V |
| Ohms, 2- and 4-wire | `R1` 30 Ω, `R2` 300 Ω, `R3` 3 kΩ, `R4` 30 kΩ, `R5` 300 kΩ, `R6` 3 MΩ, `R7` 30 MΩ |
| DC and AC current | `R-1` 300 mA, `R0` 3 A |
| Extended ohms | One range. Open terminals read about 10 MΩ. |

## Things that go wrong

- **A read times out in a hold mode.** The instrument holds one reading. `B`, `E` and `S` replace it with their own
  output, and a second `++read` finds nothing. Trigger again (`T3` or `++trg`) before reading.
- **The first reading after a change is already correct.** Changing function or range discards the old reading; no
  settling read is needed. Three immediate reads after a change all carried the new function.
- **`++read` on the wrong address** times out after the read timeout; a write to an address nobody listens on returns
  `error: no listener` at once.
- **The syntax error flag stays set** until `K`, or until a serial poll if the error was allowed to raise SRQ.

## Timing

Time per reading, 50 Hz line setting, range fixed:

| Setting | DC volts | AC volts, AC current | Extended ohms |
|---|---|---|---|
| `N3 Z0` | 15 ms (66 /s) | | |
| `N3 Z1` | 20 ms | | |
| `N4 Z0` | 33 ms | | |
| `N4 Z1` | 56 ms | 0.66 s | 0.36 s |
| `N5 Z0` | 0.27 s | | |
| `N5 Z1` | 0.51 s | 1.11 s | 0.81 s |

DC current and ohms took the same time as DC volts where they were measured (`N4 Z1`, `N5 Z1`). A single triggered
reading (`T3`, `T5` or `++trg`, then `++read`) takes the same time as a free-running one: 21 ms, 57 ms and 0.51 s at
3½, 4½ and 5½ digits with autozero on. Autorange can add range changes on top; fix the range for a steady rate.

## Status byte (serial poll)

`++spoll` returns the status byte as a decimal number. `Mxx` chooses which of bits 0–5 pull SRQ; `++srq` reads the
SRQ line.

| Bit | Value | Mask | Meaning |
|---|---|---|---|
| 0 | 1 | `M01` | Reading available |
| 2 | 4 | `M04` | Syntax error |
| 3 | 8 | `M10` | Hardware error†: self test, converter, or a bad checksum in the calibration memory; details in the error register |
| 4 | 16 | `M20` | Front-panel SRQ key† |
| 5 | 32 | `M40` | Calibration failed† |
| 6 | 64 | | SRQ is asserted by this instrument |
| 7 | 128 | | Power-on; seen once after switching on |

Waiting for a slow reading without polling it to death:

```
F1R1N5Z1T4M01K      hold, SRQ on reading available, clear flags
T3                  trigger
++srq               -> 0 … then 1 after 0.51 s
++spoll             -> 65 (also releases SRQ)
++read              -> +00.0001E+0
M00                 SRQ off
```

## Status bytes

`B` followed by `++read` returns five raw bytes.

| Byte | Bits | Meaning |
|---|---|---|
| 1 | 7–5 | Function 1–7, as in `F` |
| 1 | 4–2 | Range, counted from 1 at the function's lowest range |
| 1 | 1–0 | Digits: 1 = 5½, 2 = 4½, 3 = 3½ |
| 2 | 0 | Internal trigger (`T1`) |
| 2 | 1 | Autorange |
| 2 | 2 | Autozero |
| 2 | 3 | Line frequency switch set to 50 Hz† |
| 2 | 4 | Front terminals† |
| 2 | 5 | Calibration enabled†: must be 0 |
| 2 | 6 | External trigger (`T2`) |
| 3 | | SRQ mask |
| 3 | 7 | Power-on SRQ switch was on at power-up† |
| 4 | 0 | Calibration memory checksum bad†, set when such a range is selected or by the self test |
| 4 | 1–5 | RAM self test, ROM self test, converter slope, converter self test, converter link† |
| 5 | | Internal DAC setting, 0–63†; for diagnostics |

After `++clr` this instrument answers `2d 1f 00 00 22`: DC volts, 3 V range, 5½ digits; internal trigger, autorange,
autozero, 50 Hz, front terminals.

## Is the calibration memory intact?

The calibration constants sit in battery-backed memory, and the battery is as old as the instrument. The instrument
checks the checksum of the selected range's constants every time it takes a reading†, and reports a failure as a
hardware error (status byte bit 3) with bit 0 of the error register.

```
++clr               self test
K                   clear old flags
F1R-2N4T1           then each range of each function in turn, with time for one reading
…
++spoll             bit 3 (value 8) must be 0
E                   then ++read -> 00
```

If both stay clear after every range has been selected, the stored calibration is still valid. This says nothing
about how far the instrument has drifted since it was calibrated. `verify.py` runs this check.

## Back up the calibration memory

Do this once for every HP 3478A you meet, before the battery decides for you. With a copy of the constants the
battery can be replaced without sending the instrument for calibration.

```
python3 calram.py buscraft-xxxxxx.local 1 hp3478a-calram-2026-11-28.bin
```

[calram.py](calram.py) reads all 256 four-bit locations three times, refuses to write anything unless the three
passes are identical, and saves the bytes as the instrument sent them (`.bin`) with a readable listing (`.txt`). It
takes under ten seconds and leaves the instrument as it was. Run it again with the name of an existing backup and it
compares the instrument with that file instead, which is the check to make after a battery change.

Keep the file somewhere that outlives the computer, and note the instrument's serial number with it: the constants
belong to one instrument only.

How it works, for when the script is not at hand:

- The undocumented command `W` followed by one raw address byte (0–255) makes the instrument send one byte,
  `0x40`–`0x4F`. The low four bits are the content of that location.
- The address byte must reach the instrument unchanged and with nothing after it: `++eos 3` on the adapter, and an
  ESC character (27) before the address byte so that the adapter passes values like 10, 13 and 27 through.
- Put the instrument in hold (`T4`) first so that a new reading cannot replace the reply.
- Addresses 1 to 247 hold 19 records of 13 locations: six for offset, five for gain, two for a checksum. A record
  is valid when the sum of its first eleven locations plus the checksum (as a two-digit hex number) is 255. On the
  instrument we read, all 19 were valid, three of them all zeros with checksum `FF`.

The script labels each record with a range. Those labels come from community notes and were not confirmed by
measurement; the record layout and the checksum rule were.

Writing the memory back (`X`, with CAL ENABLE on) is not part of this skill. It has not been tried here.

## Verification

[verify.py](verify.py) repeats the checks behind this skill on any HP 3478A and reports what differs:

```
python3 verify.py buscraft-xxxxxx.local 1
```

| | |
|---|---|
| Verified on | HP 3478A, front terminals, 50 Hz setting, GPIB address 1 |
| Adapter | BusCraft Pico W prototype, `fw-pico` 0.1.0, over USB and TCP |
| Date | 2026-11-28 |
| Calibration memory | Read three times with `calram.py`, passes identical, 19 of 19 record checksums valid; the meter measured normally afterwards |
| Not exercised (†) | External trigger input, rear terminals, 60 Hz setting, hardware and calibration errors, front-panel SRQ key, what the display shows, remote/local indication, restoring the calibration memory |

## Sources

References only; nothing is copied from them.

- Measurements on the instrument, 2026-11-28: the primary source for everything not marked †.
- *3478A Multimeter Operator's Manual*, Hewlett-Packard, manual part number 03478-90005, printed February 1983,
  chapter III "Remote Programming": the items marked †, and a cross-check of everything else. The measured behaviour
  agreed with the manual in every point compared.
- Community notes on the undocumented calibration memory commands. `calram.py` uses the read command described
  there and takes the range names of the records from them; the write command is deliberately left out:
  [EEVblog forum thread](https://www.eevblog.com/forum/repair/hp-3478a-how-to-readwrite-cal-sram/),
  [Tom Verbeure's write-up](https://tomverbeure.github.io/2022/12/02/HP3478A-Multimeter-Calibration-Data-Backup-and-Battery-Replacement.html).

HP is a trademark of its owner. BusCraft is an independent project and is not affiliated with or endorsed by the
instrument's manufacturer.
