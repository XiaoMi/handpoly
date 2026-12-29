# Proposal

## Why

The multi-board architecture (board-qualified builds, descriptor-driven board
control, single-job CI over discovered boards) exists but has only ever been
exercised by one board. Adding the official Raspberry Pi Pico 2 as a second
repository target realizes the roadmap's Case A: same RP2350 family, a
structurally different board — no load switches, no external mux chips — whose
only switchable function is the DUT debug lines' `swd`/`uart` select. The
firmware must support boards whose descriptor declares zero rails and zero
muxes, and the MicroPython `hand` API must make that emptiness explicit rather
than incidental.

## What Changes

- Add the `pico2` target board under `firmware/boards/pico2/`:
  `pico2.h` (repository-owned board header replicating the pico-sdk `pico2`
  chip facts: RP2350A, external 4 MB QSPI flash W25Q080), `board_config.h`
  (id `pico2`, 30 GPIOs, 0 rails, 0 muxes, 160 KiB MicroPython heap, DUT debug
  pads SWCLK 16 / SWDIO 17, DUT UART `uart0` TX 16 / RX 17 — pin-aligned with
  `hand_rp2354b`), and `board_ctrl.c` (empty rail and mux tables, reserved
  pins 16/17 plus the onboard nets 24/25/29).
- Express empty resource sets in the descriptor contract as NULL tables with
  zero counts (the engine and the `hand` module pools already guard zero
  counts); pin the zeros with `static_assert`.
- Spec deltas:
  - `mcu-target`: fix the "stock SDK board is rejected" scenario (its invalid
    example `-DPICO_BOARD=pico2` becomes valid), and add the RP2350A build
    requirement and the external-QSPI boot requirement parallel to the
    RP2354B/stacked-flash ones.
  - `micropython-hand`: add the requirement that boards may declare no rails
    and no muxes — empty `names()` tuples, `ValueError` on every rail/mux name,
    unchanged module surface.
- Delete `firmware/CMakePresets.json` (the per-board presets): no spec, CI,
  doc or `AGENTS.md` reference `--preset`, and the documented build commands
  are the CI-equivalent plain `cmake -S firmware -B build/<board>
  -DPICO_BOARD=<board>`; board-qualified artifact names catch a mismatched
  build at flash time.
- Update the flashing docs (README.md, README.zh-CN.md, firmware/README.md)
  to list both boards and note the pico2 board in `firmware/docs/hand-module.md`.
- CI needs no edits: the single-job firmware workflow already discovers,
  builds, and asserts every complete board directory.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `mcu-target`: the second repository target (`pico2`, RP2350A, external
  4 MB QSPI flash) joins the board-selection requirement, with its own
  package and boot-device requirements; the stock-board rejection example no
  longer names `pico2`.
- `micropython-hand`: the `hand` API explicitly supports target boards that
  declare no rails and no muxes (empty resource sets are legal and observable).

## Out of Scope

- RP2040 or non-RP2350-family targets; the Pico 2 W variant (Wi-Fi board).
- SWO capture and nRESET driving on `pico2` (the firmware drives neither on
  any board; the DAP probe reports nRESET high and never drives it).
- Host-side or control-link board identification (boards are identified by
  `hand.board`, board-qualified artifact names, and binary info).
- Adding more boards; restoring the deleted host-side firmware contract test
  suite (dropped by owner direction in `firmware-ci-single-job`).
