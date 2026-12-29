# Tasks

## 1. Flash size matches the chip

- [x] 1.1 In `CMakeLists.txt`, add
      `set(PICO_FLASH_SIZE_BYTES "(2 * 1024 * 1024)")` **after** the
      `include(.../pico_sdk_init.cmake)` line and **immediately before**
      `pico_sdk_init()`, and add
      `target_compile_definitions(hand-fw PRIVATE "PICO_FLASH_SIZE_BYTES=(2 * 1024 * 1024)")`
      after `add_executable()`. Both values are quoted. One comment above the
      `set()` states why the pair is needed (the board file has already supplied
      4 MB for the linker region, and the C macro comes from the board header
      unless it is defined here) and why the placement is after the include. Verify: `rm -rf build && cmake -B build`
      then `cat build/pico-sdk/src/rp2_common/pico_standard_link/pico_flash_region.ld`
      prints `LENGTH = (2 * 1024 * 1024)`, and
      `cmake --build build -j --target hand-fw -- VERBOSE=0` leaves
      `build/CMakeFiles/hand-fw.dir/flags.make` containing
      `PICO_FLASH_SIZE_BYTES=` with the 2 MB expression; paste both.
- [x] 1.2 Show that the flash bounds check is now the chip's size, from the
      three places that decide it: the command-line define in
      `build/CMakeFiles/hand-fw.dir/flags.make`; the board header's `#ifndef`
      guard that would otherwise supply 4 MB
      (`lib/pico-sdk/src/boards/include/boards/pico2.h:78-81`); and the check
      itself, `hard_assert(flash_offs + count <= PICO_FLASH_SIZE_BYTES)` in
      `lib/pico-sdk/src/rp2_common/hardware_flash/flash.c:214-218`, which is
      live in a release build (`hard_assert` under `NDEBUG`,
      `lib/pico-sdk/src/common/pico_base_headers/include/pico/assert.h:38-52`).
      Paste all three. State plainly in the report that nothing calls
      `flash_range_erase`/`flash_range_program` yet - both are absent from
      `arm-none-eabi-nm build/hand-fw.elf` - so this is code-level evidence and
      the first runtime exercise belongs to the store change.

## 2. The reserved region is enforced at link time

- [x] 2.1 Add `cmake/hand-fw.ld` containing `INCLUDE "memmap_default.incl"` and
      `ASSERT(__flash_binary_end <= 0x101EF000, "...")` whose message names the
      reserved flash data region, and select it with
      `pico_set_linker_script(hand-fw ${HAND_FW_PATH}/cmake/hand-fw.ld)`. The
      comment above the assertion says why the ceiling exists and that
      `0x101EF000` is the only copy of the number. Verify:
      `grep -c "cmake/hand-fw.ld" build/CMakeFiles/hand-fw.dir/link.txt` prints 1
      after a configure, `cmake --build build -j` exits 0,
      `arm-none-eabi-nm build/hand-fw.elf | grep __flash_binary_end` is at or
      below `0x101EF000`, and touching `cmake/hand-fw.ld` re-links the image.
      Paste all four.
- [x] 2.2 Prove the assertion fires: temporarily change the ceiling in
      `cmake/hand-fw.ld` to `0x10040000` (below the current image end), build,
      and paste the link error showing the assertion message; then restore
      `0x101EF000`, rebuild, and confirm the build is clean again. This is the
      only task that demonstrates the requirement's failure scenario. Also state
      what happens when the image exceeds the 2 MB region itself: GNU ld reports
      the section that will not fit in `FLASH` and the assertion is never
      evaluated, which is why the requirement's scenario is scoped to an image
      that still fits the region.

## 3. Flashing and integration

- [x] 3.1 Confirm both documented flashing paths stay out of the data region, and
      say which records each one writes. Decode every 512-byte record of
      `build/hand-fw.uf2` (family id at offset 28, target address at 12, payload
      size at 16) and report, separately: the rp2350-arm-s records
      (`0xe48bff59`) and their minimum/maximum address, which is what
      `tools/flash.sh` writes with `picotool load -f -x`; and any record of
      another family, with its address and payload size. The second group is
      picotool's RP2350-E10 absolute record at `0x10FFFF00`: state that on a
      2 MB part it maps to `0x001FFF00`, inside the erratum sector, and that a
      BOOTSEL drag-and-drop writes it while `picotool load` skips it. Verify:
      paste the decoded ranges, both block counts, and one line per group saying
      which addresses it covers; the image group must end below `0x101EF000`.
- [x] 3.2 Confirm nothing in the firmware can reach the region yet: verify
      `git grep -n "flash_range_erase\|flash_range_program" -- src port tools`
      returns no hit, so no code path issues a flash operation at all.
- [x] 3.3 Integration check on a clean tree: `rm -rf build && cmake -B build &&
      cmake --build build -j` with 0 `warning:` lines and a memory report showing
      the 2 MB region (301 640 B FLASH, 230 368 B RAM, ~14.4% used);
      `bash tools/test_port.sh` prints `351/351 PASS`; `openspec validate --all`
      reports 0 failed. Paste each result.

## Workflow follow-up

- Archive the change once the requirements above are reviewed and satisfied.
- Verify the archived spec set with `openspec validate --all`.

## 4. Code review round 1 nits

- [x] 4.1 `CMakeLists.txt`, the comment above `set(PICO_FLASH_SIZE_BYTES ...)`:
      state the hazard the reviewer measured - this plain `set()` shadows the
      cache entry a `-DPICO_FLASH_SIZE_BYTES=...` on the cmake command line
      creates, so that flag is silently ignored and the value changes only here
      (and in the layout's spec). Verify: `sed -n '/The chip has 2 MB/,/^set(PICO_FLASH_SIZE_BYTES/p' CMakeLists.txt`
      is pasted in full, `cmake -B /tmp/cfg-check -DPICO_FLASH_SIZE_BYTES="(1024*1024)" > /dev/null`
      then `cat /tmp/cfg-check/pico-sdk/src/rp2_common/pico_standard_link/pico_flash_region.ld`
      still shows 2 MB, and `cmake --build build -j` exits 0.
- [x] 4.2 `CMakeLists.txt`, the comment above
      `target_compile_definitions(hand-fw PRIVATE "PICO_FLASH_SIZE_BYTES=...")`:
      state that the define is scoped to this target, so any future target that
      compiles the SDK's flash code must carry it too or its bounds check
      silently reverts to the board header's 4 MB. Verify: the comment block is
      pasted, `grep -c "target_compile_definitions" CMakeLists.txt` shows the
      define is still target-scoped, and `cmake --build build -j` exits 0 with
      `bash tools/test_port.sh` printing `351/351 PASS`.
