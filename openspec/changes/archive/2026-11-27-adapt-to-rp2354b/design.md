# Design

## Context

See `proposal.md` - Why. Facts that shape the approach:

- The build currently selects the RP2350 **A** package through the board
  header: `pico2.h` sets `#define PICO_RP2350A 1`
  (`lib/pico-sdk/src/boards/include/boards/pico2.h`), and
  `lib/pico-sdk/src/rp2350/hardware_regs/include/hardware/platform_defs.h`
  turns that into `NUM_BANK0_GPIOS 30`, `NUM_ADC_CHANNELS 5`,
  `ADC_BASE_PIN 26`. With `PICO_RP2350A 0` the same header gives
  `NUM_BANK0_GPIOS 48` — the QFN-80 part the HAND board actually mounts
  (RP2354B, per the schematic citation in `port/hand_ctrl.h`).
- RP2354 is software-identical to RP2350: the only difference is the 2 MB
  flash die stacked in-package (Winbond 16 Mbit). The pinned SDK 2.3.1 has no
  `rp2354`-specific code and needs none; the bootrom, USB controller,
  PIO, UART and pad blocks are the B-package silicon either way. RP2354B
  ships the A4 stepping.
- The board header is resolved from `PICO_BOARD_HEADER_DIRS`
  (`lib/pico-sdk/cmake/generic_board.cmake:4-12`): the list is searched for
  `<PICO_BOARD>.h`, the SDK's own boards directory is appended last, and
  `pico_board_cmake_set()` / `pico_board_cmake_set_default()` lines are
  parsed from any board header found there (`generic_board.cmake:24-34`).
- The PIO layer self-adjusts to the pad count:
  `PICO_PIO_USE_GPIO_BASE` defaults to `(NUM_BANK0_GPIOS) > 32`
  (`lib/pico-sdk/src/rp2_common/hardware_pio/include/hardware/pio.h:150-155`),
  so the B-package build compiles the GPIO-base machinery the A-package
  build left out. `src/dap/probe_hal_rp2350.c` already pins base 0 for its
  pins 16/17 and claims all SMs first (`probe_hal_rp2350.c:52-73`), and
  `src/dap/cap_hal_rp2350.c` saves/restores the base around program
  add/remove; the host fixture already models the base API and a 48-pin part
  (`tools/test_cap_hal.c:98`).
- The `hand` module's own nets are all below GPIO30: rails 0–6, USB mux 7,
  UART muxes 8–11, reset 19 (`port/hand_ctrl.c`), DUT debug lines 16/17.
- `machine.Pin` stores the id in a `uint8_t` and its refusal predicate
  (`hand_pin_id_refused`, `port/hand_ctrl.c:171-178`) rejects only 0–11 and
  16–17 — ids 30–255 already pass the guard and reach the SDK GPIO calls, so
  under a 30-pad build they name pads the build does not have.
- The host regression for `machine.Pin` compiles the real `port/machine_pin.c`
  against the recording fake `tools/fake_machine_gpio.c`
  (`tools/test_port.sh:196-245`); the fake's arrays cover pins `< 32`
  (`tools/fake_machine_gpio.h`, `FAKE_MACHINE_GPIO_COUNT (32)`).
- The worktree needs `git submodule update --init` (per `AGENTS.md`) before
  any build task can run.

## Goals / Non-Goals

**Goals:**

- The build's chip facts equal the RP2354B's: 48 pads, 2 MB stacked flash as
  the boot device, board header owned here.
- GPIO 30–47 are usable from scripts (`machine.Pin`) and from the pin seam,
  with the existing refusal groups untouched.
- A build that targets the wrong package fails to compile, not at runtime.
- No change to flash layout, identity surfaces, USB, or the DAP/UART/capture
  behavior.

**Non-Goals:**

- Using the B package's extra peripherals (8-channel ADC on GPIO40–47, 24
  PWM channels) — no consumer exists yet.
- Exposing pins 30–47 through the `hand` module (it only names the board's
  own nets).
- Renaming the identity strings to "RP2354" (see D6).
- Changing the flash layout or its spec (see D7).

## Decisions

### D1 - The board header is a new in-repo file, selected by path

`cmake/boards/hand_rp2354b.h` carries only the chip facts this board has:

```c
pico_board_cmake_set(PICO_PLATFORM, rp2350)
#define PICO_RP2350A 0
#define PICO_BOOT_STAGE2_CHOOSE_W25Q080 1
#define PICO_FLASH_SPI_CLKDIV 2
pico_board_cmake_set_default(PICO_FLASH_SIZE_BYTES, (2 * 1024 * 1024))
#ifndef PICO_FLASH_SIZE_BYTES
#define PICO_FLASH_SIZE_BYTES (2 * 1024 * 1024)
#endif
```

Nothing else: pico2's UART/LED/I2C/SPI/SMPS/VBUS pin defaults are Pico-board
facts the firmware never uses (`pico_enable_stdio_uart` is 0, no LED, no
ADC), so they are dropped rather than inherited. `CMakeLists.txt` sets
`PICO_BOARD hand_rp2354b` and `PICO_BOARD_HEADER_DIRS` to the new directory
before `include(pico_sdk_init.cmake)` — board resolution runs inside that
include, and `generic_board.cmake` re-caches `PICO_BOARD_HEADER_DIRS` with a
FORCE, so a plain `set()` beforehand is what survives.

Alternatives rejected:

- `-DPICO_RP2350A=0` compile flag: the board header's unconditional
  `#define PICO_RP2350A 1` is parsed after the command-line define and
  wins the redefinition, so the flag would be silently swallowed — the wrong
  package with a warning.
- Reusing an SDK B-package board (e.g. `weact_studio_rp2350b_core.h`): every
  such header carries another board's flash size, pins and peripherals; the
  chip facts would still not be ours.
- Keeping `pico2` and overriding in CMake: that is the state this change
  exists to end — the A-package assumption is spread across the header and
  the two flash-size corrections in `CMakeLists.txt`.

### D2 - The flash-size plumbing stays, with updated comments

The two existing corrections in `CMakeLists.txt` remain and keep their
placement: the `set(PICO_FLASH_SIZE_BYTES "(2 * 1024 * 1024)")` before
`pico_sdk_init()` (it also shadows any `-DPICO_FLASH_SIZE_BYTES=...` command
line cache entry) and the target-scoped compile define that `hardware_flash`'s
bounds check compiles with. What changes is the comments: "the pico2 board
definition claims 4 MB" is no longer the reason; the board header now defaults
to 2 MB and the `set()`/define exist to keep the value single-sourced against
command-line overrides and future targets that compile the SDK's flash code.

### D3 - Boot stage 2 stays `W25Q080`

`boot2_w25q080.S` configures a Winbond die for quad-I/O continuous-read XIP
and its header already names the W25Q16JV as supported — the RP2354 in-package
die is exactly that family (Winbond 16 Mbit). The bootrom boots the internal
flash through the same QMI path as an external one, so the choice carries over
unchanged, including `PICO_FLASH_SPI_CLKDIV 2`.

Alternative kept in reserve, not chosen: `boot2_generic_03h` (or slower
CLKDIV/RXDELAY) if the stacked die misbehaves at the tuned timing. First flash
on the real board is the acceptance gate (tasks 5.x).

### D4 - PIO needs no source change; the pad count flips its mode

With `NUM_BANK0_GPIOS 48`, `PICO_PIO_USE_GPIO_BASE` turns on and the SDK
gains the GPIO-base machinery (a wider `pio_sm_config`, pin numbers stored
absolute and adjusted by the block's base). Both PIO consumers already
behave correctly under it:

- `probe_hal_rp2350.c` claims every SM before touching GPIOBASE and calls
  `pio_set_gpio_base(probe_pio, 0U)` — pins 16/17 with base 0 encode
  identically in both modes.
- `cap_hal_rp2350.c` saves the block's base, fails cleanly if it cannot set
  base 0, and restores the saved base after program removal; the host fixture
  covers the restore-after-removal order and the "PIO1 on a 48-pin part"
  base change.

The generated PIO headers (`probe.pio`, `cap.pio`) recompile through
`pico_generate_pio_header()`; their pins are 16/17 and the wrap targets are
below 32, so nothing in the programs depends on the pad count.

### D5 - A compile-time assertion pins the package

`port/hand_gpio.c` — the pin seam TU — gets
`static_assert(NUM_BANK0_GPIOS == 48, "...")` with a message naming the
RP2354B. A build that regresses to an A-package board fails to compile
instead of silently shipping a 30-pad image that accepts `Pin(30)` into
nowhere. `hand_gpio.c` is device-only (host tests compile `hand_ctrl.c`
against `tools/fake_hand_pins.c`), so the SDK include the assert needs adds
no host-build dependency.

### D6 - Identity strings stay `RP2350`

`MICROPY_HW_MCU_NAME "RP2350"` (`port/mpconfigport.h:69`) and every other
identity surface stay as `device-identity` specifies them. "RP2350" is the
family name and remains true for an RP2354B; renaming to "RP2354B" would
ripple through USB strings, `DAP_Info`, the REPL banner and the host-side
identity assertions in the same breath as a build-target fix, for no
functional gain. If product naming wants "RP2354", that is a separate
identity change with `device-identity` as its delta.

### D7 - The flash-layout spec is left untouched, on purpose

The E10 reservation keeps its rationale on RP2354B. SDK-generated flash UF2s
still carry the E10 absolute block (default for flash builds); a BOOTSEL
drag-and-drop writes it — erasing the whole last 4 KB sector before the
256-byte page — regardless of the chip stepping, because the write happens
because the block is in the file. `picotool load` (the `tools/flash.sh` path)
recognizes and skips it. So `0x001FF000`–`0x001FFFFF` must stay free of
stored data exactly as `flash-layout` already requires, and the 2 MB region
the spec fixes is precisely the in-package flash of the RP2354B. No delta,
no scenario changes.

### D8 - The host regression covers the new pads

`FAKE_MACHINE_GPIO_COUNT` grows 32 → 48 and the `machine.Pin` host cases add
the B-package edges: `Pin(32)` constructs and drives (the new spec scenario),
`Pin(47)` is the highest pad the build has, and the refusal groups re-check
unchanged at 0–11/16–17. `Pin(48)` is deliberately not given a case: with 48
pads compiled in, id 48 is out of range for the SDK and follows the
spec's "no further check" truncation behavior, as ids above the pad count
always have. `tools/fake_hand_pins.*` is untouched — the `hand` module's nets
end at GPIO19.

## Risks / Trade-offs

- [Stacked-flash XIP timing on the RP2354B die] → First flash and boot on the
  real board is an explicit acceptance task; D3 names the fallback
  (`generic_03h` stage 2 or conservative CLKDIV/RXDELAY) if the tuned W25Q080
  path fails to boot.
- [`PICO_PIO_USE_GPIO_BASE 1` changes `pio_sm_config`'s layout and the SM
  config path] → Both consumers are exercised: the host fixture models the
  base API, and the on-hardware SWD task re-runs `tools/test_swd.py` against
  the new build before the change is called done.
- [Wider `gpio_*_masked` helpers become 64-bit in the SDK] → The pin seam's
  masks are `1u << pin` with pin ≤ 19 and go through the SDK's inline
  wrappers, which forward to the 64-bit variants when `NUM_BANK0_GPIOS > 32`;
  behavior for the board's nets is unchanged, and the pair-write atomicity
  argument in `hand_gpio.c` still holds (same aliasing registers).
- [`machine.Pin` ids 30–47 pass the guard today and name nonexistent pads] →
  This is exactly the latent bug the change removes; until the board lands,
  the firmware keeps behaving as the current spec says, and no
  compatibility window is needed because no working behavior changes.
- [Worktree submodules missing] → Build tasks start from
  `git submodule update --init` per `AGENTS.md`.

## Migration Plan

Single image swap, no data migration: the flash layout, UF2 family and data
region are byte-identical between the pico2 build and the hand_rp2354b build,
so `tools/flash.sh` over a running old image just works, stored files
survive, and rolling back is rebuilding the old branch and flashing it (the
pico2 image also boots on the RP2354B — it is the same silicon with the wrong
pad count — so rollback loses nothing but the pads above 29).

## Open Questions

None. The one question this change could have carried — whether the identity
strings say RP2354 — is answered as "not now" by D6, and whether the last
sector reservation survives the chip change is answered by D7.
