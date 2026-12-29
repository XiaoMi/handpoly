# Design

## Context

See `proposal.md`. State of the code this change builds on (all applied and
archived):

- `firmware/cmake/board.cmake` requires every target to provide
  `firmware/boards/<board>/{<board>.h, board_config.h, board_ctrl.c}`, points
  `PICO_BOARD_HEADER_DIRS` at the board directory, and asserts the board
  header resolves to the repository's file.
- The board descriptor (`firmware/port/hand_board.h`) is a pure-C11 contract:
  `hand_board_desc_t` carries `rails`/`rail_count` and `muxes`/`mux_count`
  pointers plus counts, and `reserved_pins`/`reserved_pin_count`.
- `firmware/port/hand_ctrl.c` (engine) touches `hand_board.rails`/`.muxes`
  only inside count-guarded loops or behind count refusals, so NULL tables
  with zero counts are safe; `firmware/port/modhand.c` sizes its static
  object pools with `(HAND_BOARD_RAIL_COUNT > 0U ? ... : 1U)` /
  `(HAND_BOARD_MUX_COUNT > 0U ? ... : 1U)` — zero counts already compile and
  behave.
- `machine.Pin` id admission derives from the descriptor (rails + mux pins +
  `reserved_pins`, bounded by `gpio_count`), pinned to `NUM_BANK0_GPIOS` by a
  compile-time assertion in `firmware/port/hand_gpio.c`.
- `swd_uart_hw_rp2350.c`, `probe_hal_rp2350.c` and `cap_hal_rp2350.c` read the
  DUT debug pads from `HAND_BOARD_SWCLK_PIN`/`HAND_BOARD_SWDIO_PIN` and the
  DUT serial pads from `HAND_BOARD_DUT_UART_*`; `cap_hal_rp2350.c` asserts
  `SWDIO == SWCLK + 1` and that the PIO GPIOBASE choice matches the pad
  range (pads 16/17 → GPIOBASE 0).
- `.github/workflows/firmware.yml` is a single job that discovers every
  complete board directory, builds each into an isolated `build/<board>`, and
  asserts the board-qualified ELF and its binary-info program name.
- The host-side firmware contract test suite was deleted (owner direction,
  `firmware-ci-single-job`); verification is clean per-board builds and
  on-board runs.
- pico-sdk's `boards/pico2.h` declares the chip facts: `PICO_RP2350A 1`,
  `PICO_BOOT_STAGE2_CHOOSE_W25Q080 1`, `PICO_FLASH_SPI_CLKDIV 2`,
  4 MB flash. Its remaining content is only unused `PICO_DEFAULT_*`
  suggestions (UART/I2C/SPI/LED pin options) that the firmware never reads.

## Goals / Non-Goals

**Goals:**

- Add `pico2` as a complete, buildable, flashable second target with zero
  changes to shared firmware code, the engine, or CI.
- Make empty resource sets an explicit, spec-backed shape of the `hand` API.
- Keep `pico2`'s DUT debug pads pin-aligned with `hand_rp2354b` (owner
  decision) so both boards share one wiring convention.

**Non-Goals:**

- Any new `hand` module feature, any rail/mux capability, SWO or nRESET
  support, Pico 2 W, host-side board identification.

## Decisions

### D1 - Repository-owned `pico2.h` replicates the SDK pico2 chip facts

`firmware/boards/pico2/pico2.h` carries exactly the chip facts, in the same
dual CMake/C form as `hand_rp2354b.h`:

```c
pico_board_cmake_set(PICO_PLATFORM, rp2350)
#define PICO_RP2350A 1
#define PICO_BOOT_STAGE2_CHOOSE_W25Q080 1
#ifndef PICO_FLASH_SPI_CLKDIV
#define PICO_FLASH_SPI_CLKDIV 2
#endif
pico_board_cmake_set(PICO_FLASH_SIZE_BYTES, (4 * 1024 * 1024))
#ifndef PICO_FLASH_SIZE_BYTES
#define PICO_FLASH_SIZE_BYTES (4 * 1024 * 1024)
#endif
```

`board.cmake` forces the board header to resolve to the repository's file, so
the SDK's `boards/pico2.h` is never read; the facts must be replicated rather
than `#include_next`-ed, because CMake parses only the first resolved board
header and would miss the SDK's `pico_board_cmake_set` lines behind an
include. No `PICO_DEFAULT_*` definitions: the firmware consumes none (same as
`hand_rp2354b.h`). The replication is a deliberate drift surface (a SDK
submodule bump could change the facts); the two boards build side by side in
CI, which keeps the repository honest about what each board declares.

### D2 - Empty rails and muxes are NULL tables with zero counts

`board_config.h` declares `HAND_BOARD_RAIL_COUNT (0U)` and
`HAND_BOARD_MUX_COUNT (0U)`; `board_ctrl.c` passes `.rails = NULL`,
`.rail_count = HAND_BOARD_RAIL_COUNT`, `.muxes = NULL`,
`.mux_count = HAND_BOARD_MUX_COUNT`, with `static_assert`s pinning both
counts to zero (mirroring the array-size asserts on `hand_rp2354b`). No
zero-length array idiom: zero-size arrays are a GNU extension, and the
engine's count-guarded access (verified in Context) makes NULL the honest
expression. No shared-code change is needed — the `hand` module pools, the
descriptor lookups, and the boot-default state handling already guard zero
counts.

### D3 - Reserved pins: the two DUT debug pads plus the three onboard nets

`board_ctrl.c` reserves `{16, 17, 24, 25, 29}`:

- 16/17 — the DUT debug header pads (SWCLK/SWDIO, doubling as DUT UART
  TX/RX); `machine.Pin` must never steal the lines the probe, the bridge and
  the debug select own.
- 24 (VBUS sense), 25 (onboard LED), 29 (VSYS monitor / ADC3) — Pico 2
  onboard nets with fixed board functions, not free pads for bit-banging.

The `machine.Pin` whitelist on `pico2` is therefore `0..15, 18..23, 26..28`,
with ids `>= 30` refused as nonexistent pads (`gpio_count` 30).

### D4 - DUT debug pads pin-aligned with hand_rp2354b (owner decision)

`HAND_BOARD_SWCLK_PIN 16`, `HAND_BOARD_SWDIO_PIN 17`, DUT UART index 0 with
TX 16 / RX 17 and `USE_AUX 0` — identical to `hand_rp2354b`. This satisfies
`cap_hal_rp2350.c`'s pairing and GPIOBASE asserts unchanged, keeps one
two-wire debug convention across boards, and exercises the DUT-UART/SWD pad
sharing that `swd-uart-mode` specifies. Wiring on the Pico 2: the DUT's SWCLK,
SWDIO (and GND) jump to GPIO16/17; `hand.debug.select("uart")` lends the same
two pads to the DUT serial bridge.

### D5 - Delete the preset mechanism; one cmake command shape

`firmware/CMakePresets.json` (the `hand_rp2354b` preset introduced by the
parameterization change) is deleted. Nothing references it: CI builds with
explicit `cmake -S firmware -B build/<board> -DPICO_BOARD=<board>`, and no
spec, doc or `AGENTS.md` line mentions `--preset`. One command shape for
humans and CI removes the two-forms problem, and the per-board preset
additions this change would otherwise carry. The board↔build-directory
binding becomes a documented convention — per-board directories avoid
cross-board stale `genhdr`/qstr state, and the board-qualified artifact names
(`hand-fw-<board>.uf2`, binary info) make a mismatched build visible at flash
time. Accepted trade-off (owner direction, YAGNI): forgetting
`-DPICO_BOARD` silently builds the default board into the target directory;
artifact naming is the backstop.

### D6 - Heap, USB, and identification stay as-is

`HAND_BOARD_MP_HEAP_SIZE` stays `160U * 1024U` (RP2350A and RP2354B share the
520 KB SRAM budget, and the heap is already board-configurable). USB
descriptors are unchanged — the board is identified by `hand.board`
(`"pico2"`), the board-qualified artifact names, and RP2350 binary info, not
by VID/PID, matching the identity approach already in `mcu-target`.

### D7 - Verification is per-board builds plus one data-store round trip

The host contract suite is gone (owner direction, `firmware-ci-single-job`),
and this change adds a board directory to an already-verified engine and API
with no shared-code changes — its risk is small. Verification is deliberately
minimal (YAGNI, owner direction): clean builds of both boards; the CI single
job re-checks discovery, build, artifact names and binary info on every PR;
and one on-board data-store round trip — store a file, drag-and-drop reflash,
read it back. That round trip exercises the only board-specific runtime fact
this change introduces (the store region's 4 MB offset) together with the
`flash-layout` data-region guarantee. The REPL surface, debug select and Pin
admission ride on the generic implementation already verified on
`hand_rp2354b` and are not re-tested per board.

## Risks / Trade-offs

- [The SDK pico2 facts are duplicated in the repository header] → Five
  stable chip facts; both boards build side by side in CI on every firmware
  change, and any divergence surfaces as a failed or suspicious build rather
  than silently.
- [Pins 16/17 sit next to SDK-suggested SPI pins on Pico 2's header] → The
  firmware uses no SPI; the reservation in D3 keeps scripts off the pads, and
  the wiring convention is documented.
- [Empty-descriptor REPL behavior has never run on real hardware] → Accepted
  per owner direction: the generic engine, module pools and whitelist
  derivation are already landed and verified, the data-store round trip
  exercises the descriptor end to end on hardware, and CI builds both boards
  on every change.

## Migration Plan

Additive: a new board directory, spec deltas and docs, plus the removal of
the unused preset file. No shared
code changes, so there is no rollback surface beyond removing the board
directory.
