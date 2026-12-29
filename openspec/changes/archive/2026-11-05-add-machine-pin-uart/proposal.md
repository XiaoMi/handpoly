# Proposal

## Why

Phase 1 landed the REPL `machine` module with register access only
(`mem8`/`mem16`/`mem32`). Scripts on the VM can now peek and poke registers,
but ordinary board automation — driving a GPIO, talking to a serial device —
still has no API, so even trivial I/O scripts require register-level address
math.

## What Changes

- Extend the REPL `machine` module with `machine.Pin`: digital GPIO with
  input/output modes, pull configuration, value read/write, `on`/`off`/`toggle`,
  and re-init.
- Extend it with `machine.UART`: the RP2350 hardware UARTs (UART0/UART1),
  fixed 8N1 framing, configurable baudrate, default TX/RX pads per UART,
  `write`/`read`/`readline`/`any`/`deinit`.
- **BREAKING** (latent): the phase-1 boundary requirement made any attribute
  other than `mem8/16/32` raise `AttributeError`; scripts asserting that
  `machine.Pin` or `machine.UART` are absent would now break. No such scripts
  are known.
- No pin-claim or conflict protection (explicit simplification, per direction):
  any GPIO id and either UART can be configured, including pins the firmware
  itself uses. Misuse can wedge an active debug session; recovery is the same
  as for raw register writes (watchdog reboot / double-reset BOOTSEL).
- Out of scope this phase: pin IRQs, alternate functions, PWM/ADC, UART flow
  control, parity/word-length options, TX/RX buffer sizing.

## Capabilities

### New Capabilities

- None.

### Modified Capabilities

- `micropython-machine`: the API-surface-boundary requirement changes (Pin and
  UART join the surface); new requirements define Pin and UART behavior.

## Impact

- Code: two new port sources — `port/machine_pin.c` and `port/machine_uart.c`,
  locally derived (trimmed, MIT notice preserved) from
  `micropython/ports/rp2/machine_pin.c` and `machine_uart.c`; upstream provides
  no port-independent Pin/UART implementation, and the rp2 originals are
  IRQ-centric with rp2-port-only build dependencies (board pin headers,
  `MP_STATE_PORT` roots), so linking them as-is is not viable. The module
  table in `port/modmachine.c` gains two entries; `cmake/micropython.cmake`
  lists both sources.
- Build: uses the pico-sdk `hardware_gpio`/`hardware_uart` libraries already
  reachable through `pico_stdlib`; no new SDK libraries. `MICROPY_PY_MACHINE`
  stays 0, so the full upstream machine module remains compiled out.
- Acceptance stays compile-gated (no board attached): genhdr-wiped full build
  plus symbol checks; REPL scenarios are again deferred to a Workflow
  follow-up, as in phase 1.
