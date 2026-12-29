# Proposal

## Why

The board's MCU is an RP2354B (QFN-80, 48 GPIO pads, 2 MB stacked flash —
`port/hand_ctrl.h` cites the schematic page), but the firmware is still built
with `PICO_BOARD pico2`, which is an RP2350 **A**-package definition
(`PICO_RP2350A 1`, 30 pads). The build therefore compiles against a chip
variant the board does not have: GPIO 30–47 have no registers in the build,
`machine.Pin` accepts ids above 29 into pads the build does not have, and the
board actually exposes beyond GPIO29 are unreachable. RP2354 is software-identical
to RP2350 (stacked-flash variant of the same family; the pinned SDK 2.3.1
already supports the B package), so the fix is a build-target correction, not
an SDK change.

## What Changes

- Add an in-repo board header `cmake/boards/hand_rp2354b.h` — `PICO_RP2350A 0`
  (48 pads), 2 MB flash default, W25Q080 boot-stage-2 choice (the RP2354
  stacked flash is a Winbond 16 Mbit die, same family as W25Q16JV that
  `boot2_w25q080` supports) — and build with `PICO_BOARD hand_rp2354b` via
  `PICO_BOARD_HEADER_DIRS`, replacing `pico2`.
- GPIO 30–47 become real, compiled-in pads: `NUM_BANK0_GPIOS` moves 30 → 48,
  so `machine.Pin(30–47)` works (the refusal groups GPIO0–11 and GPIO16–17
  are unchanged).
- No change to the `hand` module's nets (rails GPIO0–6, USB mux 7, UART mux
  8–11, reset 19), the DUT debug lines (16/17), the SWD/UART bridge, or the
  capture backend — all already < 30, and the PIO GPIO-base handling in
  `probe_hal_rp2350.c` / `cap_hal_rp2350.c` already pins base 0 and
  save/restores, which is exactly what the B-package build requires once
  `PICO_PIO_USE_GPIO_BASE` turns on (`NUM_BANK0_GPIOS > 32`).
- Flash layout is unchanged and its spec stays correct as written: 2 MB was
  already forced (`PICO_FLASH_SIZE_BYTES`), the 64 KB data region and the
  last-4 KB-sector reservation keep their rationale (SDK-generated UF2s still
  carry the E10 abs-block, and a BOOTSEL drag-and-drop still erases the last
  sector regardless of stepping; `picotool` skips it).
- Identity strings are unchanged: the machine name stays
  `Xiaomi HAND with RP2350` (family naming; `device-identity` is untouched).
- Host regression keeps pace: the `machine.Pin` recording fake covers pads to
  47 and gains cases for ids ≥ 30; a compile-time check pins
  `NUM_BANK0_GPIOS == 48`.
- Hardware bring-up on the RP2354B board (boot/XIP from stacked flash, REPL
  pad access ≥ 30, SWD, DUT UART) is an explicit acceptance task.

## Capabilities

### New Capabilities

- `mcu-target`: the MCU variant and package the firmware is built for —
  RP2354B, 48 pads, 2 MB stacked flash as the boot device, board header owned
  by this repository — so build-target drift (as seen with `pico2`) is a
  spec violation, not a silent assumption.

### Modified Capabilities

- `micropython-machine`: the Pin-construction requirement's accepted pad range
  widens from this build's RP2350A pads 12–29 to this build's 48 pads
  12–47 (still excepting 16–17); refusal groups and truncation behavior are
  unchanged.

## Impact

- Build: `CMakeLists.txt` swaps the board (and its 4 MB-flash comment block
  shrinks to the parts still true); new `cmake/boards/hand_rp2354b.h`. No
  submodule changes; SDK 2.3.1 and the pinned TinyUSB are unchanged.
- Firmware sources: a compile-time target assertion; behavior-neutral
  otherwise (the pad-count and PIO-base changes are picked up from the SDK
  headers).
- Host tests: `tools/fake_machine_gpio.{c,h}` capacity, new Pin cases in the
  machine-pin host test; `tools/fake_hand_pins` unchanged (board nets ≤ 19).
- Docs: `docs/hand-module.md` pad range text (0–29 → 0–47, open ids
  12–15 and 18–47).
- Hardware: first-class requirement that the image boots on RP2354B
  (A4 stepping) and drives pads 30–47; requires the board for final
  acceptance.
