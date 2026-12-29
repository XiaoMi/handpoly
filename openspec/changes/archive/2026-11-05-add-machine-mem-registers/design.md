# Design

## Context

The MicroPython port here is embed-style: `MICROPY_SOURCE_PORT` holds only five
hand-fw files (`cmake/micropython.cmake`), and no `machine` module is registered.
Upstream v1.29 already compiles the whole extmod set into the build — including
`extmod/machine_mem.c` (gated by `MICROPY_PY_MACHINE_MEMX`, which defaults to
`MICROPY_PY_MACHINE` = 0, so the object file is currently empty) — and
`extmod/modmachine.h` declares the `machine_mem8_obj` / `machine_mem16_obj` /
`machine_mem32_obj` singletons plus `machine_mem_type`. The full machine module
(`extmod/modmachine.c`) is gated by `MICROPY_PY_MACHINE`, hard-errors without
`MICROPY_PY_SYS_EXIT`, and mandates port-provided hooks (`mp_machine_idle`,
reset/freq/lightsleep, pin glue) far beyond phase 1. The VM runs on core 1;
peripheral registers are memory-mapped and visible from either core, so a plain
pointer dereference on core 1 is a valid register access. `mpconfigport.h` sets
port-level `MICROPY_PY_*` macros directly (e.g. `MICROPY_PY_TIME`); only board
overrides go into compile definitions.

## Goals / Non-Goals

**Goals:**
- `import machine` works in the REPL with exactly `mem8`/`mem16`/`mem32`.
- Alignment-checked access with upstream's exact `ValueError` behavior.
- Build-only acceptance for this phase (no board attached).

**Non-Goals:**
- The rest of the machine API (`Pin`, `ADC`, `UART`, `reset`, `freq`, ...).
- Address-range filtering or an access whitelist.
- On-hardware verification (deferred to a follow-up change when a board exists).
- Any USB/DAP/scheduling change.

## Decisions

- **Turn on only `MICROPY_PY_MACHINE_MEMX`, keep `MICROPY_PY_MACHINE` at 0**
  (`port/mpconfigport.h`, next to `MICROPY_PY_TIME`). This compiles the already-listed
  `machine_mem.c` for real while `extmod/modmachine.c` stays compiled out.
  *Alternative considered*: enable the full `MICROPY_PY_MACHINE` and reuse
  upstream's module table — rejected: it requires `MICROPY_PY_SYS_EXIT`, a dozen
  mandatory port hook symbols, and registers classes we do not implement; the
  link would fail. *Alternative considered*: hand-write mem8/16/32 in the port —
  rejected: duplicates tested upstream code for no benefit.
- **Register a minimal module from a new `port/modmachine.c`**: globals table
  with `__name__`, `mem8`, `mem16`, `mem32` (pointers taken from
  `extmod/modmachine.h`), then `MP_REGISTER_MODULE(MP_QSTR_machine,
  mp_module_machine)`. Because `MICROPY_PY_MACHINE` stays 0, upstream defines no
  competing `mp_module_machine`, so a successful link is itself the proof that
  registration is unique. The file includes only py-core headers, keeping it
  valid for the qstr preprocessing pass (which runs without pico include paths —
  a constraint documented in `cmake/micropython.cmake`).
- **Keep upstream's default address resolver.** We define neither
  `MICROPY_MACHINE_MEM_GET_READ_ADDR` nor `..._WRITE_ADDR`, so
  `machine_mem_get_addr` applies the alignment check and raises
  `ValueError("address %08x is not aligned to %d bytes")` — exactly what the
  spec pins. The macros remain the escape hatch if a later phase needs masking.
- **CMake wiring**: add `port/modmachine.c` to both `MICROPY_SOURCE_PORT` and
  `MICROPY_SOURCE_QSTR` (it carries `MP_QSTR_*` / `MP_REGISTER_MODULE`). Per the
  existing comment, genhdr is not rebuilt from list changes, so the build task
  wipes `build/genhdr` first. The qstr-list entry is load-bearing: the upstream
  table naming these qstrs sits inside `#if MICROPY_PY_MACHINE`, compiled out
  here, so genhdr has none of them until our file is scanned.
- **No new SDK libraries**: `machine_mem.c` touches only py-core headers; no
  `hardware_*` target is added.

## Risks / Trade-offs

- [A register write can hang the device (clocks, USB controller, watchdog,
  core-0-owned peripherals)] → Accepted and documented: register access is a
  debug tool, not sandboxed. Recovery path already exists: watchdog reboot and
  `pico_bootsel_via_double_reset` BOOTSEL entry (both in the image today).
- [Python can disturb core-0/DAP state through raw registers] → Out of scope
  for phase 1 by design; ownership conventions arrive with the peripheral
  classes (e.g. `Pin`) that will broker access. Noted in help text of later
  phases, not enforced here.
- [Stale `build/genhdr` after touching the qstr source lists] → The build task
  wipes `build/genhdr` before rebuilding; a stale-qstr failure would otherwise
  be silent or a link error.

## Migration Plan

Revert the three touched files (`port/mpconfigport.h`, `port/modmachine.c`,
`cmake/micropython.cmake`) to remove the module; no data, protocol, or
compatibility impact.

## Open Questions

None.
