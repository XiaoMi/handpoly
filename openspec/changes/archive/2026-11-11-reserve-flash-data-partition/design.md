# Design

## Context

See `proposal.md` - Why for the 4 MB/2 MB mismatch. What shapes the approach:

- `PICO_FLASH_SIZE_BYTES` reaches the image by two independent routes, and both
  have to be corrected: the linker's `FLASH` region is generated at configure
  time from the CMake variable (`pico_flash_region.template.ld` →
  `FLASH(rx) : ORIGIN = 0x10000000, LENGTH = ...`), while the C macro that
  bounds `hardware_flash`'s erase and program
  (`hard_assert(flash_offs + count <= PICO_FLASH_SIZE_BYTES)`,
  `lib/pico-sdk/src/rp2_common/hardware_flash/flash.c:216`) falls back to the
  `#ifndef` in the board header, never to the CMake value
  (`lib/pico-sdk/src/boards/include/boards/pico2.h:78-81`).
- `pico_board_cmake_set_default()` only sets a value when the variable is still
  undefined (`lib/pico-sdk/cmake/generic_board.cmake:30-34`), so a value set
  before `pico_sdk_init()` wins over the board file.
- Today's image ends at `0x10049a48` (301 640 B), and the map's flash region is
  4 MB (`build/hand-fw.elf.map:4789`), so nothing currently constrains growth.
- The UF2 produced by the build covers `0x10000000`-`0x10049B00`
  (RP2350 family blocks, 256-byte granularity), and `tools/flash.sh` writes that
  UF2 with `picotool load -f -x`.

## Goals / Non-Goals

**Goals:**

- Every flash limit the firmware enforces equals the chip's real size.
- A build that would place code where stored data lives fails while linking.
- The reservation is expressed in one place and needs no source file.

**Non-Goals:**

- The store itself: format, records, API, wear, atomicity, and the core-lockout
  write path are all later work.
- Fixing the rest of `PICO_BOARD pico2` (LED, board name, USB bootloader
  defaults) for this hardware.
- Preventing a full-chip erase from clearing the region.

## Decisions

### D1 - The chip size is pinned on both routes

The board file is parsed when `CMakeLists.txt:22` includes
`pico_sdk_init.cmake`, i.e. before `project()`; the `set()` therefore goes
**after that include and immediately before `pico_sdk_init()`**, and its
placement is part of the decision, not an accident:

- `set(PICO_FLASH_SIZE_BYTES "(2 * 1024 * 1024)")` there replaces the 4 MB the
  board parse left behind, and the generated `pico_flash_region.ld` reads
  `LENGTH = (2 * 1024 * 1024)`;
- `target_compile_definitions(hand-fw PRIVATE "PICO_FLASH_SIZE_BYTES=(2 * 1024 * 1024)")`
  after `add_executable()`, so `hardware_flash` compiles its bounds check
  against the real chip. Without it the board header's `#ifndef`
  (`pico2.h:79-81`) supplies 4 MB no matter what the CMake variable says.

Both values are quoted: unquoted, CMake splits them on the spaces and the
parentheses, and the region file and the define both come out mangled.

*Alternative rejected:* setting the size *above* line 22. The board parser then
sees the variable already defined and appends it to `PICO_BOARD_CMAKE_OVERRIDES`,
which `pico_base_headers` turns into an interface compile definition
(`generic_board.cmake:29-33`, `pico_base_headers/CMakeLists.txt:12-15`) - it
works, and it makes the explicit define redundant, but the macro would then
arrive through a side effect of the board parser instead of a line a reader can
see. One explicit mechanism beats two implicit ones.

*Alternative rejected:* editing the board definition or adding a custom board.
It would also change the parts of the board description this hardware may not
share, which is a separate decision.

*Alternative rejected:* leaving the 4 MB claim and only enforcing the ceiling.
The SDK's own bounds check would still accept offsets past the end of the chip,
so a future store could write into nothing and call it success.

### D2 - The reservation is a link-time assertion in a project-owned script

New `cmake/hand-fw.ld`:

```
INCLUDE "memmap_default.incl"
ASSERT(__flash_binary_end <= 0x101EF000, "...reserved for flash data...")
```

selected with `pico_set_linker_script(hand-fw ${HAND_FW_PATH}/cmake/hand-fw.ld)`
(SDK `pico_standard_link/CMakeLists.txt:82`, which feeds `-T` at line 334).
`__flash_binary_end` is `PROVIDE`d by `section_flash_end.incl`, which the
included tree reaches before the assertion runs.

*Alternative rejected:* `pico_override_flash_size(hand-fw "(2*1024*1024 - 64*1024)")`,
the SDK's dedicated knob. It shrinks the linker region exactly as wanted but
also redefines `PICO_FLASH_SIZE_BYTES` for the target
(`pico_standard_link/CMakeLists.txt:133-138`), so the SDK's own
`hard_assert(flash_offs + count <= PICO_FLASH_SIZE_BYTES)` would refuse every
erase and program inside the reserved region - the region would become
unreachable through the SDK API that any store has to use.

*Alternative rejected:* the SDK's `section_extra_post_end.incl` override hook,
which is documented for exactly this ("to add custom asserts"). Its file name
already exists in the SDK's own script include directory, and `ld` resolves
`INCLUDE` against the `-L` paths in the order given (verified: the first match
wins), so an override only takes effect if our path is searched before the
SDK's. A project-owned script has no name to collide with.

*Alternative rejected:* a `POST_BUILD` check that inspects the ELF. It fails
after the UF2 has been produced, and needs a helper script.

### D3 - 64 KB just below the erratum sector

Data region `0x001EF000`-`0x001FEFFF` (`0x101EF000`-`0x101FEFFF`), image ceiling
`0x101EF000`, which leaves 1.65 MB of headroom over today's 301 640 B.

- One sector down from the top, because the top sector is not available: the
  RP2350-E10 erratum workaround writes `0x001FF000`-`0x001FFFFF`. The SDK keeps
  the same sector free for the same reason
  (`pico_btstack/include/pico/btstack_flash_bank.h:28-39`), and the UF2's
  absolute-family record targets `0x10FFFF00`, which a BOOTSEL drag-and-drop
  maps into that sector.
- Near the top rather than "just past the image": the offset must be a constant,
  or the data moves every time the image grows.
- 64 KB rather than one sector: any power-loss-safe scheme needs at least two
  places to alternate between, and a region 16 sectors wide leaves room for a
  ring or an A/B pair without revisiting the layout. Size costs nothing here -
  erase time is per sector, and the bytes are otherwise unusable for code.
- The base is 4 KB aligned but not a power of two; a round base is not worth
  giving up the sector the erratum path erases.

*Alternative rejected:* keeping the data region at `0x001F0000`, 64 KB to the
very top. A BOOTSEL drag-and-drop then erases the sector holding the top 4 KB of
stored data on every reflash.

*Alternative rejected:* 60 KB at `0x001F0000`-`0x001FEFFF`. Same effect and a
rounder ceiling, but describes the region by the number that survives rather
than by the sector that is excluded.

*Alternative rejected:* 8 KB (minimum for A/B). Legitimate, but leaves no
headroom for anything that grows, and buys nothing: the flash above the image is
free either way.

### D4 - The number lives in the linker script only

There is no C consumer yet, so no header and no `-D` define: the assertion holds
the only copy of `0x101EF000`. When a store appears, the offset becomes a CMake
variable that both generates this assertion and the compile-time define, the way
`cmake/version.cmake` already feeds `port/version.c` - one source, two outputs.

### D5 - What "reflash keeps the data" rests on

The UF2 carries two families, and only one of them is the image:

- 1179 records of family `0xe48bff59` (rp2350-arm-s) covering
  `0x10000000`-`0x10049B00`; `tools/flash.sh` writes these with
  `picotool load -f -x`.
- One record of the absolute family `0xe48bff57` at `0x10FFFF00`, 256 bytes of
  `0xEF` - picotool's RP2350-E10 erratum block. `picotool load` skips it
  ("Ignoring RP2350-E10 absolute block"); a BOOTSEL drag-and-drop hands the file
  to the bootrom, which does not skip it, and on a 2 MB part the address maps to
  `0x001FFF00`, inside the erratum sector.

Both documented paths therefore stay out of the data region, for different
reasons, and that is why the region ends at `0x001FEFFF`. A full-chip erase (a
nuke, `picotool erase`, a padded full-flash image) still clears everything; the
spec states the guarantee the documented paths give and no more.

### D6 - The write-side hazard is recorded, not solved

Writing flash from a running image stops both cores: `flash_exit_xip_func()`
takes the flash out of memory-mapped mode, so nothing can execute from it. On
this firmware `flash_safe_execute()` is additionally not usable as-is: it takes
the `multicore_lockout` branch on RP2350 with FreeRTOS and refuses with
`PICO_ERROR_NOT_PERMITTED` unless core 1 has called
`multicore_lockout_victim_init()`, which nothing does today. The pattern that
works is MicroPython's own `ports/rp2/rp2_flash.c:171`: lock the other core out
first, then erase with interrupts disabled from a RAM-resident function. That
work belongs to the store change; it is recorded here so the reservation is not
mistaken for a solved problem.

## Risks / Trade-offs

- [A future hardware batch has different flash] -> size is a configuration value
  and a spec literal; changing it is a spec change, intended friction.
- [The data region base is not a power of two] -> address arithmetic subtracts
  `0x001EF000` instead of masking; the alignment that matters (4 KB) holds, and
  the excluded sector is worth more than a round base.
- [Our own future writes could target the erratum sector] -> the store change
  must keep its writes inside `0x001EF000`-`0x001FEFFF` for the same reason the
  SDK does; "The last 4 KB sector holds no stored data" is the requirement it
  has to honour.
- [The image grows into the reservation] → the link fails with a message naming
  the region; the answer is a layout decision (move the region or accept less
  data), not a silent overlap.
- [The SDK's default binary type is pinned] → `cmake/hand-fw.ld` includes
  `memmap_default.incl` explicitly, so a later switch to `copy_to_ram` or
  `no_flash` would be ignored rather than half-applied. One line to change,
  with the assertion carried over.
- [The 2 MB override is order-sensitive and split in two] → moving the `set()`
  above the SDK include silently turns the explicit define into a redundant one
  (the board parser records the override instead), and dropping the define
  leaves the macro at the board's 4 MB while the region is right; a task
  verifies the generated region file *and* the macro in the compile flags, so a
  future edit cannot fix one and drop the other.
- [Nothing proves the layout on hardware] → verification is by the map file, the
  UF2 block addresses, and a deliberate trip of the assertion during the change.

## Migration Plan

Plain rebuild and reflash; the region is unused, so there is no data to migrate
and rollback is a revert. An image linked under the 2 MB ceiling runs the same
on a board with larger flash; a board with smaller flash is not supported.

## Open Questions

None.
