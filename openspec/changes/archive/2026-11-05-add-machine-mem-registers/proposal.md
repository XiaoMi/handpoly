# Proposal: Add the `machine` module (phase 1: register read/write)

## Why

The MicroPython environment on the REPL CDC has no hardware access at all: there
is no `machine` module, so Python cannot read or write RP2350 peripherals. The
first increment of hardware access should be the smallest one — memory-mapped
register access (`machine.mem8` / `mem16` / `mem32`) — because it needs no pin,
clock, IRQ, or scheduling integration, yet already lets REPL scripts inspect and
poke any peripheral (scratch registers, pad controls, peripherals before a
dedicated driver exists).

## What Changes

- New `machine` module in the MicroPython REPL exposing exactly three objects in
  phase 1: `machine.mem8`, `machine.mem16`, `machine.mem32` — subscript-based
  unsigned reads and writes of 8/16/32-bit registers at integer addresses.
- Implementation reuses upstream `extmod/machine_mem.c` (already in the build's
  extmod source list, currently compiled out behind `MICROPY_PY_MACHINE_MEMX`):
  the change turns that macro on and registers a minimal `machine` module table
  from a new `port/modmachine.c`.
- The full upstream machine module (`extmod/modmachine.c` with `Pin`, `ADC`,
  `UART`, `reset`, `freq`, ...) is deliberately NOT enabled in this phase; later
  phases will add dedicated peripheral classes.
- No board testing in this phase: no board is attached; the acceptance gate is a
  clean build (`cmake --build build`) whose successful link proves the new
  module and the previously-dead `machine_mem.c` symbols resolve. On-hardware
  REPL verification is deferred to a follow-up change once a board is available.
- **NOT changed**: USB descriptors, DAP behavior, control link, scheduling, and
  the device-identity surfaces are untouched; no pico-sdk peripheral library is
  newly linked (`machine_mem.c` is pure py-core code).

## Capabilities

### New Capabilities

- `micropython-machine`: the hardware-facing API surface the MicroPython
  environment exposes (`machine` module): register access in phase 1, growing to
  peripheral classes in later phases.

### Modified Capabilities

None.

## Impact

- Firmware: `port/mpconfigport.h` (one new `MICROPY_PY_MACHINE_MEMX` define),
  new `port/modmachine.c` (module globals + `MP_REGISTER_MODULE`),
  `cmake/micropython.cmake` (add the file to `MICROPY_SOURCE_PORT` and the qstr
  scan list; genhdr regeneration required).
- Host tools: none.
- User-visible: `import machine` works in the REPL and offers `mem8/mem16/mem32`;
  misaligned addresses raise `ValueError`; other `machine.*` names do not exist
  yet (`AttributeError`).
- Risk, accepted by design: register writes can corrupt runtime state (clocks,
  USB controller, core-0-owned peripherals) and hang the VM — this is inherent
  to register-level access and documented, not filtered.
