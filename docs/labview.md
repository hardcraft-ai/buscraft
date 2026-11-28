# Using BusCraft from LabVIEW

BusCraft appears on the network as a plain TCP socket on port 5025. LabVIEW can read an instrument through it with its
built-in TCP functions: no driver, no VISA installation and no change to the adapter.

**Tested:** 2026-11-28, LabVIEW 2026 Q3 (64-bit) on Ubuntu 24.04, BusCraft Pico W prototype (`fw-pico` 0.1.0) on
Wi-Fi, a bench multimeter at GPIB address 1. A single reading arrived on the first run.

**Not tested yet:** a VISA socket resource (`TCPIP0::<address>::5025::SOCKET`), the USB serial port, and LabVIEW on
Windows or macOS. They are expected to work the same way, but nobody has run them.

## One reading

Open a new VI and place these five functions on the block diagram, left to right. Quick Drop (Ctrl+Space, then the
name) finds each one.

| # | Function | Inputs |
|---|---|---|
| 1 | TCP Open Connection | `address`: the adapter's IP address or its name, `buscraft-xxxxxx.local` (`++id` over USB prints it); `remote port`: `5025` |
| 2 | TCP Write | `data in`: `++addr 1\n++read\n` |
| 3 | TCP Read | `mode`: `CRLF`; `bytes to read`: `100`; `timeout ms`: `5000` |
| 4 | TCP Close Connection | |
| 5 | Simple Error Handler | |

Wire `connection ID` from each function to the next (1 → 2 → 3 → 4), and `error out` to `error in` along the same
chain, ending in the error handler. Create an indicator on `data out` of TCP Read. Run the VI: the indicator shows
the reading, for example `+3.01590E+0`.

Two details decide whether it works:

- **Line feeds in the command.** Right-click the string constant and enable **'\' Codes Display** before typing, so
  that `\n` is sent as a line feed and not as two characters. LabVIEW then shows the space as `\s`; that is correct.
- **Read mode.** `CRLF` returns as soon as the instrument's reply ends, when the instrument terminates its replies
  with carriage return and line feed, as most do. The adapter's own replies (`++ver`, `++lines` and so on) end in a
  line feed only; read those in `Immediate` mode instead.

`++addr 1` selects the instrument at GPIB address 1, and `++read` addresses it to talk and returns what it sends.
Any other line is sent to the instrument as it is, so `++addr 1\n*IDN?\n++read\n` queries an SCPI instrument.

## Continuous measurement

- Send `++addr 1\n` once, in its own TCP Write, before the loop.
- Put a While Loop around TCP Write (`++read\n`) and TCP Read, with a Wait (ms) inside. Leave TCP Open Connection
  before the loop and TCP Close Connection after it.
- Convert `data out` with Fract/Exp String To Number and wire the result to a Waveform Chart.

Measured with a Python client over the same socket, the adapter and a 3½-digit reading take about 14 ms per round
trip (median over 3000 readings), so the loop rate is set by the instrument's integration time, not by the link.

## Troubleshooting

| Error | Meaning |
|---|---|
| 56 at TCP Read | No reply within the timeout. Check the GPIB address; `++read` on a wrong address times out after 1.2 s on the adapter. |
| 63 at TCP Open Connection | Connection refused: wrong address or port, or the adapter is not on the network. `++wifi` over USB shows its address. |
| Reply is `error: no listener` | Nothing on the bus accepted the command: instrument off, cable loose or wrong address. |

The adapter serves one TCP client at a time; a new connection replaces the previous one.

---

LabVIEW is a trademark of National Instruments Corporation. BusCraft is an independent project and is not affiliated
with or endorsed by NI.
