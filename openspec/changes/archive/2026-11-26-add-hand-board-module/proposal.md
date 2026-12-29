# Proposal

## Why

Product plugin scripts drive the board's power switches, target reset and mux
selects through raw `machine.Pin` calls, with board pin numbers hard-coded in
each product document (`tools/h743bench/actions.py` carries `PIN_3V3 = 1` and
`PIN_NRESET = 19`). That is fragile and unsafe in three ways:

- Pin numbers, polarities and safe combinations are duplicated in every
  product plugin and break silently when the board changes.
- Each UART mux group has a forbidden select combination — both selects high
  shorts the host serial port to the product-internal MCU — that two
  independent pin writes can produce.
- `machine.UART` binds UART0 and UART1 to pads that are board-internal control
  nets on this board (GPIO0 is the SW1V8 rail enable, GPIO4 the SWDC1
  pass-through enable): constructing a UART drives an enable with its idle TX
  level.

This change gives scripts one named interface for the board functions and
closes the control pins to raw access. It is the first of three: the SWD/UART
mode switch and its CDC bridge follow in a second firmware change, and the
host-side channel follows in the `hand` repository.

## What Changes

- New MicroPython module `hand`:
  - `hand.power`: seven named rails (`1v8`, `3v3`, `5v`, `12v`, `dc1`, `dc2`,
    `dc3`), each switched and queried by name, plus switching everything off.
  - `hand.debug`: the target reset line — pulse, hold, release.
  - `hand.uart_mux[1]` and `hand.uart_mux[2]`: a two-state select, `host` or
    `external`. The isolated and forbidden select combinations become
    unreachable.
  - `hand.usb_mux`: a two-state select, `host` or `external`.
- **BREAKING**: `machine.Pin` raises `ValueError` for GPIO0–11, the
  board-internal power and mux control nets, without touching the pin. Other
  ids are unchanged.
- **BREAKING**: `machine.UART` is removed; `machine.UART` raises
  `AttributeError`.
- Unchanged on purpose: boot defaults stay hardware-defined (rails off, both
  muxes to `host`), a soft reset does not change any switched state, and these
  functions stay script-only — the host reaches them through `hand call`.

Out of scope, for later changes: the SWD/UART select and state on
`hand.debug`, the CDC bridge, any host-side control or status, power-up
sequencing as an API, and SWO.

## Capabilities

### New Capabilities

- `micropython-hand`: the `hand` module exposed to plugin scripts — its module
  surface, the power rails, the target reset line, the UART mux groups, the
  USB mux, and the rule that boot defaults and a soft reset leave switched
  state alone.

### Modified Capabilities

- `micropython-machine`: `UART` leaves the module surface (its two UART
  requirements are removed), and `Pin` refuses GPIO0–11 with `ValueError`.

## Impact

- Code: one new port source for the `hand` module, registered in the module
  table and the qstr list (`port/modmachine.c`, `cmake/micropython.cmake`);
  `port/machine_pin.c` refuses GPIO0–11 before any register write;
  `port/machine_uart.c` is deleted. No new pico-sdk libraries.
- Placement: everything here runs on core 1 as plain GPIO access. None of
  these pins is used by core 0, so no arbitration is involved.
- Board facts relied on, from the hardware specification and the schematic:
  rail enables on GPIO0–6 (active high, pulled down), USB mux select on GPIO7,
  UART mux selects on GPIO8–11, target reset on GPIO19; boot defaults are all
  rails off and both muxes to `host`. Which of GPIO2 and GPIO3 carries 5V and
  12V is settled against the netlist during implementation.
- Plugins: any plugin using `machine.Pin` on GPIO0–11, or `machine.UART`,
  breaks. `tools/h743bench/actions.py` is migrated in this change. The `hand`
  repository needs no code change: it meets these APIs only as fixture text in
  its own tests.
- Acceptance: a host regression for the name-to-pin mapping and argument
  validation, a clean build with symbol checks, and an on-board group (rails,
  reset, both muxes) that must pass before archive.
