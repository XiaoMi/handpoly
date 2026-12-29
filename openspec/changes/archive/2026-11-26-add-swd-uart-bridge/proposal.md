# Proposal

## Why

The DUT debug header carries two lines, SWCLK and SWDIO, that sit idle
whenever no SWD session is running, while many products expose their serial
console on the same two wires of that connector. Today the firmware can only
drive those lines as SWD (`src/dap/probe.h`): core 0's DAP worker owns them, a
script can repurpose them only by wedging the probe, and nothing carries
serial bytes to the host.

This change lets a script lend the two lines to a serial port that the host
reaches over a new CDC interface, and take them back, without either side
being able to surprise the other. It builds on `add-hand-board-module`, which
introduces the `hand` module and closes the board control pins.

## What Changes

- `hand.debug.select("uart")` lends SWCLK/SWDIO to the serial port and
  `hand.debug.select("swd")` returns them; `hand.debug.state()` reports the
  function in effect. The boot default is `swd`, and only a script or a board
  reset changes it.
- The two lines become one serial port: GPIO16 transmits to the DUT, GPIO17
  receives from it, bridged to a third CDC interface that the host opens as an
  ordinary serial port. Baud rate, data bits, parity and stop bits come from
  the host.
- No preemption in either direction: while a DAP host holds the SWD
  connection, a request for `uart` fails with `OSError(EBUSY)`; while the
  lines are lent, `DAP_Connect` is refused and no DAP path touches them.
- **BREAKING** (latent): `machine.Pin` additionally refuses GPIO16 and
  GPIO17. A script that reconfigured the SWD lines directly now gets
  `ValueError`.
- The USB composite device gains a fifth named interface, `UART`, appended
  after CMSIS-DAP. Interface numbers 0/2/4/5 do not move.
- Limits accepted up front: polled transfer, no flow control, bytes that
  arrive while the bridge cannot take them are dropped and not counted, and
  no firmware baud-rate ceiling.

Out of scope: the host-side `swd:0` channel (`hand` repository), host-side
control of the select, drop accounting, an interrupt-driven receive path, and
SWO.

## Capabilities

### New Capabilities

- `swd-uart-mode`: which function the two debug lines carry and who may
  change it — the single owner of GPIO16/17, the script-facing switch and its
  refusals, what DAP may do in each function, and that only a script or a
  reset changes it.
- `dut-uart-bridge`: the serial port behind the lent lines — the new CDC
  interface's byte path in both functions, the line coding the host sets, and
  the delivery limits.

### Modified Capabilities

- `micropython-hand`: `hand.debug` gains `select` and `state`.
- `micropython-machine`: `Pin` also refuses GPIO16 and GPIO17.
- `device-identity`: the composite device names a fifth interface, `UART`, at
  interface numbers 6 and 7.

## Impact

- Code: the function lives in core 0 and is changed only by the DAP worker,
  which already owns the SWD connection state (`src/dap/dap_worker.c`,
  `src/dap/probe.c`). The byte path runs in the io task beside the existing
  CDC pumps (`port/usb.c`). A request/reply publication carries the script's
  request across the cores, in the style of `port/stdio_bridge.c`. The USB
  descriptors gain one CDC instance (`port/usb.c`, `port/tusb_config.h`), and
  `port/machine_pin.c` extends its closed range.
- No new pico-sdk libraries: `hardware_uart` is already linked.
- Board facts relied on: on RP2350, GPIO16 can only be UART0 transmit and
  GPIO17 only UART0 receive, so the DUT wiring is SWCLK to DUT RX and SWDIO to
  DUT TX. Both lines are 3.3 V behind 100 Ω series resistors.
- Plugins: `tools/h743bench` wires only SWCLK, SWDIO and nRESET and is not
  affected. No known script uses `machine.Pin` on GPIO16 or GPIO17.
- Dependency: this change's deltas for `micropython-hand` and
  `micropython-machine` modify requirements that `add-hand-board-module`
  introduces or renames. The change therefore validates once that one is
  archived, and its implementation starts after it.
- Hardware question carried along: with the DUT unpowered, the transmit
  line's idle high may feed the DUT through its input protection. Until
  hardware answers, the documentation tells plugin authors to power the DUT
  before switching.
- Acceptance: host regressions for the mode rules and the bridge's transfer
  limits, a clean build with symbol checks, and an on-board group that drives
  the new interface with an ordinary serial terminal (loopback, a CH344
  channel as the far end, probe-rs for the SWD side).
