# Proposal

## Why

The board's flash holds 2 MB, but the build believes it has 4 MB: the pico2
board definition supplies `PICO_FLASH_SIZE_BYTES = 4 MB`
(`lib/pico-sdk/src/boards/include/boards/pico2.h:78`), and the generated
`pico_flash_region.ld` therefore hands the linker a 4 MB `FLASH` region. Two
consequences, both silent:

- an image may grow past 2 MB and still link, producing firmware that cannot be
  written to the chip;
- the SDK's own flash bounds check (`hard_assert(flash_offs + count <=
  PICO_FLASH_SIZE_BYTES)`, `hardware_flash/flash.c:216`) validates against 4 MB,
  so an offset beyond the real chip would be accepted.

Any future on-board data storage needs a home that the image can never grow into.
Deciding that home now, from a correct chip size, is what this change does.

## What Changes

- **The build targets the chip it runs on.** `PICO_FLASH_SIZE_BYTES` is stated
  once at the top level and applied to both consumers - the linker's `FLASH`
  region and the SDK's flash bounds checks - so they agree with the hardware.
- **64 KB is reserved for data, one sector down from the top.** A
  project-owned linker script includes the SDK's default layout and asserts that
  `__flash_binary_end` stays at or below `0x101EF000` (offset `0x001EF000`); an
  image that would reach into the reservation fails to link instead of
  overwriting stored data at run time.
- **The last 4 KB sector is named as not-ours.** It is
  `0x001FF000`-`0x001FFFFF`: the RP2350-E10 erratum workaround writes it, so no
  image byte and no stored data goes there. Placing the data region just below
  it is what keeps a BOOTSEL drag-and-drop from damaging stored data.
- **No store format, no API, no reads or writes.** The region is only reserved
  and made unreachable for code. What lives inside it, and how it is written
  safely with the other core locked out, is a later change.

## Capabilities

### New Capabilities

- `flash-layout`: what the firmware claims about the chip's flash, where the
  image may end, and which region is reserved for data that must survive a
  firmware reflash.

### Modified Capabilities

None. No existing capability states anything about flash size, image extent or
reserved flash regions.

## Impact

- `CMakeLists.txt`: the flash size is pinned before `pico_sdk_init()`, and the
  linker script is selected per target.
- New `cmake/hand-fw.ld`: the SDK's default layout plus the reservation
  assertion.
- No source file changes, no behaviour change on USB, the REPL, the DAP or the
  control port. The image stays 301 640 B; its reported share of flash rises
  from 7.19% to 14.38% because the denominator becomes truthful.
- `tools/flash.sh` is unchanged, and the UF2 it writes now has to be read
  correctly: its rp2350-arm-s records cover `0x10000000`–`0x10049B00` (the
  image), and it also carries a second, absolute-family record at `0x10FFFF00`
  that `picotool load` skips but a BOOTSEL drag-and-drop writes - landing in the
  erratum sector above the data region, not in the data region. A full-chip
  erase (`picotool erase`, a nuke, or a padded full-flash image) still clears
  everything; that is a property of the flashing path, not of this layout.
- `PICO_BOARD pico2` remains the board definition even though its stated flash
  size is wrong for this hardware; this change overrides the size only and does
  not take on the rest of the board description.
- Coverage limit, accepted: nothing in the firmware calls
  `flash_range_erase`/`flash_range_program` yet, so both are absent from the
  image and the corrected bounds check cannot be exercised at run time. The
  evidence for it is compile-time (the macro the SDK's check is compiled with);
  the first runtime exercise comes with the store.
