# Design

## Context

See proposal.md for motivation. The current state that shapes the approach:

- `machine.Pin` (`port/machine_pin.c`) accepts any id with no filtering, and
  product plugins rely on that: `tools/h743bench/actions.py` switches the
  3.3 V rail with `machine.Pin(1, machine.Pin.OUT).value(1)` and holds nRESET
  with `machine.Pin(19, ...)`. `machine.UART` (`port/machine_uart.c`) binds
  UART0 to GPIO0/1 and UART1 to GPIO4/5.
- MicroPython runs on core 1, bare metal, no IRQs and no FreeRTOS
  (`port/core1.h`). Core 0's firmware uses none of GPIO0–11 or GPIO19; its
  only GPIO is the SWD pair on GPIO16/17 (`src/dap/probe.h`).
- Board wiring, from the hardware specification (`hand/doc/hardware.md`) and
  the schematic (`docs/AI_BURN_1029.pdf`):

  | Function | GPIO | Net | Encoding | Hardware default (strap) |
  |---|---|---|---|---|
  | rail `1v8` | 0 | SW1V8 | high = on | off (1 kΩ pull-down) |
  | rail `3v3` | 1 | SW3V3 | high = on | off (pull-down) |
  | rail `5v` | 2 | SW5V | high = on | off (pull-down) |
  | rail `12v` | 3 | SW12V | high = on | off (pull-down) |
  | rail `dc1`–`dc3` | 4–6 | SWDC1–3 | high = on | off (pull-down) |
  | USB mux | 7 | USB_MUX_SEL | low = host, high = external | host (pull-down) |
  | UART mux group 1 | 8, 9 | UART_MUX1_SEL1, _SEL2 | (1,0) = host, (0,1) = external | host (SEL1 pull-up, SEL2 pull-down) |
  | UART mux group 2 | 10, 11 | UART_MUX2_SEL1, _SEL2 | same | host |
  | target reset | 19 | nRESET_OUT | low = reset | undriven; no pull on the HAND board, so the level is the DUT's |

  (0,0) on a UART mux group isolates it and (1,1) shorts the host port to the
  product-internal MCU. The four rail enables are GPIO0–3 in ascending order
  on the schematic (page 3, U4 top-edge pins 76–79: SW1V8, SW3V3, SW5V,
  SW12V), so GPIO2 is the 5 V rail and GPIO3 the 12 V rail.
- Two RP2350 facts the design depends on: output value and output enable are
  separate SIO registers, and `gpio_put_masked()` changes several pins with
  one register write (`hardware/gpio.h`). A pad resets with its input
  disabled and the pad isolated (`pads_bank0.h`: IE 0, ISO 1), so a pin's
  strap level is not readable until both are changed (measured on the board
  in task 5.1).

## Goals / Non-Goals

**Goals:**

- One module whose names, not pin numbers, are the plugin-facing contract.
- Selections that cannot reach an unsafe combination, including on the first
  drive after boot.
- Nothing driven at boot, so the hardware defaults hold until a script acts.
- Name lookup, argument validation and pin encodings testable on the host.

**Non-Goals:**

- Any host-side visibility of power, mux or reset state.
- Power-up sequencing, rail current or voltage feedback, SWO.
- Protecting the pins against `machine.mem32`, which stays unfiltered.

## Decisions

- **D1 — Plain GPIO on core 1, no core 0 involvement.** These pins have one
  owner, so the module writes them directly with the pico-sdk GPIO calls, as
  `machine.Pin` does. No IRQ, no FreeRTOS call, no cross-core traffic, and
  every call completes on the spot, which is what the "no host" requirement
  needs. Alternative rejected: a request/reply mailbox to core 0, uniform with
  the later SWD/UART mode switch. It would add latency and IPC surface for
  plain register writes and buy nothing while the functions stay script-only.
  If host control is wanted later the functions can move behind that mailbox
  without changing the script-facing names.

- **D2 — Static objects, no heap.** The module and each sub-object (`power`,
  `debug`, `usb_mux`, the two mux groups, the seven rail switches) are static
  singletons of small types; `uart_mux` answers an integer subscript with one
  of the two group singletons. Nothing is allocated, no GC root pointer is
  registered, and C state lives outside the Python heap, so a soft reset
  leaves the switched state alone by construction. API surface lists describe
  only module- or resource-provided names: interpreter attributes such as
  `__dict__` and `__class__` retain normal interpreter behavior and do not
  count as additional API names (human ruling A).

- **D3 — One table per resource, logic apart from the pins.** Rail names, mux
  state names and each function's pin encoding live in one place each, with
  the pin access behind a narrow seam. The host regression then covers name
  lookup, the refusal of unknown names and the encodings against a fake pin
  layer, the way `tools/` already tests the DAP HALs.

- **D4 — `state()` is the module's record, starting from the hardware
  default.** Each resource records what was last selected and answers with
  that; before a script acts the record is the hardware default from the table
  above. Alternative rejected: reading the pad. Input enable resets to 0 and
  isolation to 1 on this part, so a truthful read needs two pad writes first,
  and a pin forced by
  `machine.mem32` is already outside the module's contract.

- **D5 — First drive is level first, then output enable; mux pairs change in
  one write.** Writing a pin's output enable exposes whatever its output
  register already holds, so the output levels are set while the pins are
  still undriven and the enables follow. A UART mux pair is always written
  together. Two single-pin writes were rejected: they pass through isolated or
  forbidden for the length of one write.

- **D6 — Rail off drives low.** After a rail's first use its enable stays
  driven, low for off. That matches the strap's effect and needs no pad
  reconfiguration. Returning the pin to undriven was rejected as extra pad
  work for the same outcome.

- **D7 — Reset pulse cannot be cut short.** Hold drives low, release drives
  high, and `reset()` holds for 1 ms using a wait that ignores Ctrl-C. An
  interruptible wait plus an unwind callback was rejected: it is more
  machinery, and the failure it guards against — a DUT left held in reset by
  an interrupt landing mid-pulse — is worth 1 ms of not polling.

- **D8 — `machine` narrows before it touches anything.** `Pin` checks the id
  against the closed range before any register access and raises a
  `ValueError` that names the id. `port/machine_uart.c` goes away with its two
  list entries in `cmake/micropython.cmake` and its table entry in
  `port/modmachine.c`.

- **D9 — One exception per kind of mistake.** `ValueError` for a name or state
  the module does not provide, `IndexError` for a mux group number, and
  `TypeError` for wrong arity or for assigning to `hand.uart_mux[n]`. Arguments
  are validated completely before a pin changes.

- **D10 — The surface requirement loses its phase label.** `Phase-2 API
  surface boundary` becomes `API surface boundary`: the label no longer says
  what the surface is, and the next change edits the same requirement again
  for the SWD pins.

## Risks / Trade-offs

- [GPIO2 and GPIO3: which is 5V and which is 12V] → settled from the
  schematic (page 3, U4 pins 76–79): GPIO2 is SW5V and GPIO3 is SW12V. The
  rail table is the only place it lives, and the first task records the
  evidence.
- [Plugins that use `machine.Pin` on GPIO0–11 break once this lands] → the
  refusal names the id, and the bench plugin is moved to the new names inside
  this change.
- [Recorded state can disagree with a pin forced through `machine.mem32`] →
  accepted; raw register access is unfiltered by the existing spec.
- [The 1 ms reset wait blocks the VM] → bounded at 1 ms, and only in `reset()`.
- [Rails, muxes and reset can only be verified on the board] → an on-board
  task group must pass before archive, as in earlier changes.
- [Removing a qstr-bearing source leaves stale generated entries] → the build
  gate wipes `build/genhdr` before the clean build, per the note in
  `cmake/micropython.cmake`.

## Migration Plan

Inside the change: add the module first so the bench plugin has somewhere to
go, then close the `Pin` range and remove `UART`, then migrate the bench
plugin. No persistent state is involved; reverting the commits restores the
old behavior.
