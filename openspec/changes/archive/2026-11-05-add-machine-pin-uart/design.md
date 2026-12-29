# Design

## Context

Phase 1 (`2026-11-05-add-machine-mem-registers`) established the port
pattern: `MICROPY_PY_MACHINE` stays `0`, a hand-maintained module table in
`port/modmachine.c` registers the `machine` module, and acceptance is
compile-gated (no board attached). Phase 2 adds the first real peripheral
types. Unlike `machine_mem.c` (extmod, port-independent), upstream ships
Pin/UART only per-port; the rp2 implementations are the natural base but are
IRQ-centric and coupled to rp2-port-only build inputs (`genhdr/pins.h`
machinery, port-local `modmachine.h`/`machine_pin.h`, `MP_STATE_PORT` root
arrays). This firmware runs FreeRTOS on core 0 (owns NVIC policy) with the
VM on core 1, and DAP/SWD drives GPIO16/17 via PIO.

## Goals / Non-Goals

**Goals:**

- `machine.Pin`: IN/OUT modes, pull config, `value`/`on`/`off`/`toggle`/`init`,
  constants matching the upstream rp2 port (except `PULL_NONE`, local — see
  D3).
- `machine.UART`: UART0/1, fixed 8N1, `baudrate`/`timeout` constructor args,
  default pads, polled `write`/`read`/`readline`/`any`/`deinit`.
- Maximum behavioral reuse of the rp2 upstream implementations.

**Non-Goals:**

- IRQs (Pin and UART), RX ring buffers, `virtpin`, board pin names
  (`machine.board.*`), alternate functions, OPEN_DRAIN, duty cycling.
- UART flow control, `bits`/`parity`/`stop`/`invert`, TX/RX pin selection,
  `timeout_char`, buffer sizing.
- Pin-claim / conflict protection (explicit simplification for this phase).
- Any change to `MICROPY_PY_MACHINE` gating or new pico-sdk libraries.

## Decisions

- **D1 — Vendored trim of the rp2 upstream files.** `port/machine_pin.c` and
  `port/machine_uart.c` are locally derived from
  `lib/micropython/ports/rp2/machine_pin.c` (609 lines) and
  `machine_uart.c` (705 lines), trimmed to the phase scope (~250 lines each
  expected). Alternatives rejected: compiling the rp2 files as-is (port-local
  headers, pin-defs generation, root pointers, IRQ integration — none exist
  here); enabling `MICROPY_PY_MACHINE=1` (phase 1 already showed it forces
  port hooks and fails to link); from-scratch (loses upstream-tested
  print/repr and constant semantics). Repo precedent: `sw_dp_pio.c` /
  `probe.pio` in `cmake/dap.cmake` are local MIT-preserving derivatives of
  pinned upstream files. The upstream MIT copyright header stays at the top
  of each derived file — license obligation and provenance, not decorative
  commentary.

- **D2 — No new config macros; keep the phase-1 module pattern.** The types
  are defined locally as `mp_obj_type_t machine_pin_type` /
  `machine_uart_type`; `port/modmachine.c` adds two entries to the existing
  globals table. Only py-core headers plus `hardware/gpio.h` /
  `hardware/uart.h`. `MICROPY_PY_MACHINE` stays `0`, so the upstream machine
  module remains compiled out and the uniqueness/link argument from phase 1
  carries over unchanged.

- **D3 — Pin implementation sketch.** Object is a local layout
  `{ base, uint8_t id, bool is_output, uint8_t pull }` (upstream carries
  `name`/`af_num` members and keeps direction/pull state in hardware, so its
  object shape does not transfer). Construction keeps the upstream
  `pin_init(...)` argument walk with `mp_arg_check_num` and kwargs parsing
  (forms/defaults per the delta signature — upstream's
  omitted-arg-means-unchanged behavior does NOT apply: the delta's defaults
  `IN`/`PULL_NONE`/`0` configure immediately). One deliberate divergence,
  also delta-driven: upstream re-applies pull unconditionally in `pin_init`
  (None = no pull); here pull is applied only when given. `gpio_init`,
  `gpio_set_dir`, `gpio_set_pulls`, `gpio_put`, `gpio_get`,
  `gpio_set_function(id, GPIO_FUNC_SIO)` cover everything. Drop:
  `machine_pin_irq_obj_t`, iobank0 dispatch, `shared/runtime/mpirq.h`,
  `virtpin`, named-pin lookup, print of AF/IRQ fields. Constant values are
  copied verbatim from the upstream tables: `IN=0`, `OUT=1`
  (`ports/rp2/machine_pin.h:34-35`), `PULL_UP=1`, `PULL_DOWN=2`
  (`ports/rp2/machine_pin.c:44-45`); there is no upstream `PULL_NONE`
  constant — define it locally as `0` (task 2.2 keeps the citations).

- **D4 — UART implementation sketch.** Object holds
  `{ base, uart_inst_t *uart, uint8_t id, uint32_t baudrate, mp_int_t
  timeout }`. `id` outside 0/1 raises `ValueError` (upstream behavior);
  only `baudrate`/`timeout` are accepted (positional-or-keyword per the
  delta signature), anything else hits the local args table and raises
  `TypeError` (spec boundary). Init: `uart_init`,
  `uart_set_fifo_enabled(true)`, `gpio_set_function` on the default pads —
  UART0 TX/RX GPIO0/1, UART1 TX/RX GPIO4/5 (the
  `MICROPY_HW_UART0_TX/RX` and `MICROPY_HW_UART1_TX/RX` fallback defines,
  `machine_uart.c:52-65`, applied via `gpio_set_function` in
  `mp_machine_uart_init_helper`, `machine_uart.c:417-418`). `write` →
  `uart_write_blocking`, returns buffer length. `read`/`readline` →
  busy-poll `uart_is_readable` with an `mp_hal_ticks_ms` deadline; `any` →
  `uart_is_readable ? 1 : 0` (spec allows "at least 1"). `deinit` →
  `uart_deinit`. Drop: IRQ handler, ring buffer, `py/ringbuf.h`, mutexes.

- **D5 — Concurrency stance.** No IRQs are registered, so no FreeRTOS/core-0
  interference. All SDK calls are plain register access, safe from core 1.
  Busy-poll reads block the VM thread up to `timeout` ms — acceptable because
  REPL scripts are the only VM workload and the bound is script-chosen.

- **D6 — Build wiring and acceptance.** Both new files go into
  `MICROPY_SOURCE_PORT` and `MICROPY_SOURCE_QSTR` in
  `cmake/micropython.cmake` (phase-1 lesson: qstr preprocessing runs without
  pico include paths, which is fine — py-core headers only for table files).
  Acceptance stays compile-gated: genhdr-wiped full build exits 0, `nm`
  shows `machine_pin_type`/`machine_uart_type` defined exactly once, FLASH/
  RAM deltas reported. REPL scenarios are deferred to the Workflow follow-up
  as in phase 1.

## Risks / Trade-offs

- **Vendored-trim drift**: the copies diverge from upstream over time.
  Mitigated by keeping the upstream copyright header with the source path
  noted, preserving upstream ordering where practical, and the small scope.
- **SWD/claimed pins are unguarded**: a script may wedge an active debug
  session (accepted simplification; recovery via watchdog reboot or
  double-reset BOOTSEL, same story as raw `mem32` writes).
- **Invalid pin ids**: pico-sdk asserts for ids ≥ `NUM_BANK0_GPIOS` (30 on
  this RP2350A/`pico2` build), e.g. in `gpio_set_function`; spec pins
  behavior to "follows pico-sdk" rather than promising graceful errors.
- **Blocking `read` stalls the REPL** for up to `timeout`; mitigated by the
  default being explicit and script-controlled.

## Migration Plan

Purely additive. The only behavioral overlap with phase 1 is the loosened
API-surface boundary (RENAMED + MODIFIED in the delta); phase-1 scripts that
only use `mem8/16/32` are unaffected.

## Open Questions

- None blocking. Upstream constant values and default-pad source lines are
  implementation-time verifications (tasks 2.2/3.2), already fixed by the
  spec as "upstream rp2 values except `PULL_NONE`" (local, D3).
