# Tasks

## 1. Board target: header, CMake, compile-time pin

- [x] 1.1 Add `cmake/boards/hand_rp2354b.h` with exactly the chip facts of
      design D1 (`PICO_PLATFORM rp2350`, `PICO_RP2350A 0`,
      `PICO_BOOT_STAGE2_CHOOSE_W25Q080 1`, `PICO_FLASH_SPI_CLKDIV 2`, the 2 MB
      `pico_board_cmake_set_default`/`#ifndef` pair, `PICO_RP2350_A2_SUPPORTED 1`)
      and a header comment naming the U4 part and the schematic page. In
      `CMakeLists.txt`, replace `set(PICO_BOARD pico2 ...)` with
      `set(PICO_BOARD hand_rp2354b ...)` plus
      `set(PICO_BOARD_HEADER_DIRS "${CMAKE_CURRENT_LIST_DIR}/cmake/boards")`,
      both before `include(.../pico_sdk_init.cmake)`; rewrite the flash-size
      comment block per D2 (reason: single-sourcing against command-line
      overrides, no longer "pico2 claims 4 MB"). Verify:
      `grep -E "^PICO_BOARD|PICO_BOARD_HEADER_DIRS" build/CMakeCache.txt`
      after `rm -rf build && cmake -B build` shows `hand_rp2354b` and the
      in-repo dir, and the configure does not fall back to an SDK board
      (no "Board header directory ... not found" message). Paste both.
- [x] 1.2 Add the compile-time package pin to `port/hand_gpio.c` per D5:
      `static_assert(NUM_BANK0_GPIOS == 48, ...)` naming the RP2354B in the
      message, after the SDK includes. Verify: `cmake --build build -j`
      exits 0 (the assert compiles, proving the build sees 48 pads), then a
      negative check — temporarily change the expected count to 30, rebuild,
      and paste the failing assertion message; restore 48 and rebuild clean.
- [x] 1.3 Integration check: `rm -rf build && cmake -B build && cmake --build
      build -j` with 0 `warning:` lines, `bash tools/test_port.sh` passes all
      groups, and `openspec validate` reports 0 failed. Paste the memory
      report and the test summary.

## 2. Flash and boot path carried over

- [x] 2.1 Confirm the link region and bounds check are still the chip's 2 MB
      under the new board: `cat
      build/pico-sdk/src/rp2_common/pico_standard_link/pico_flash_region.ld`
      prints `LENGTH = (2 * 1024 * 1024)`, and
      `grep "PICO_FLASH_SIZE_BYTES" build/CMakeFiles/hand-fw.dir/flags.make`
      carries the quoted 2 MB expression. Paste both. This is the D2
      carry-over check: the values must not have depended on `pico2` being
      the board.
- [x] 2.2 Confirm the E10 premise still holds on the new build (design D7):
      decode `build/hand-fw.uf2` records (family id at offset 28, target
      address at 12) and report separately the `0xe48bff59` image blocks —
      minimum/maximum address, all below `0x101EF000` — and the absolute
      E10 block at `0x10FFFF00`. Paste the ranges and block counts, with one
      line stating which flashing path writes the absolute block and which
      skips it.

## 3. Host regression for the new pads

- [x] 3.1 In `tools/fake_machine_gpio.h`, raise `FAKE_MACHINE_GPIO_COUNT`
      32 → 48 with a comment stating the new ceiling is the RP2354B pad bank
      (the reset line, GPIO19, was the old comment's reference point — keep
      that fact). Verify: `bash tools/test_port.sh` still passes — the fake's
      capacity change must not disturb the existing recordings.
- [x] 3.2 In `tools/test_hand.c` (the `machine.Pin` host cases behind
      `tools/test_port.sh`'s `test_hand` build), add the B-package edges:
      `Pin(32)` constructs and its writes reach the recording fake (spec
      scenario "Pad above the A-package range is accepted"), `Pin(47)` is
      accepted as the highest pad, `Pin(30)`/`Pin(31)` are accepted, and the
      refusal groups re-pin unchanged (`Pin(11)`, `Pin(16)`, `Pin(17)`
      refused; `Pin(12)`, `Pin(18)` accepted with no GPIO call before the
      guard). Verify: `bash tools/test_port.sh` passes with the new cases
      counted; paste the `test_hand` PASS line and the new case names.
- [x] 3.3 Update `docs/hand-module.md`'s pad paragraph: "Pass pad numbers in
      0–29 ... open ids are 12–15 and 18–29" becomes 0–47 and 12–15 plus
      18–47, keeping the truncation sentences untouched. Verify: the doc's
      pad sentence no longer mentions 29 as a ceiling, and
      `grep -n "18–47\|0–47" docs/hand-module.md` finds it.

## 4. On-hardware bring-up (board attached)

- [x] 4.1 Bring up: `git submodule update --init` (plus the tinyusb
      submodule under lib/pico-sdk per `AGENTS.md`), full build, then
      `tools/flash.sh` over a board running the previous (pico2) image.
      Verify: the board boots the new image — REPL banner readable with
      `tools/board_repl.py` or `tools/uart_term.py`; paste the banner.
      This is the mcu-target "cold boot from the stacked flash" and
      "reflash boots the new image" scenarios in one step.
- [x] 4.2 REPL scenarios for the widened pads: `import machine`;
      `p = machine.Pin(32, machine.Pin.OUT)` then `p.value(1)`/`p.value()`
      readback; `machine.Pin(1, machine.Pin.OUT)` raises `ValueError` naming
      the id; `machine.Pin(12, machine.Pin.IN)` constructs. Paste the
      transcript. If a scope/logic analyzer is at hand, drive GPIO32 and
      observe the pad; otherwise the value() readback plus a measured pad on
      any wired net is the evidence.
- [x] 4.3 SWD regression on the new build: with a target attached, run
      `tools/test_swd.py` (and `tools/test_swd_lifecycle.py` if the harness
      allows) and cycle the debug lines with `hand.debug.select('uart')` then
      `select('swd')`, confirming `hand.debug.state()` follows each call.
      Verify: the scripts exit 0; paste their summaries plus the two `state()`
      readings. This exercises `PICO_PIO_USE_GPIO_BASE 1` end to end
      (design D4).
- [x] 4.4 Data region survives a reflash: store a file over the control link
      (`fs.*`), reflash with `tools/flash.sh`, and read the file back
      unchanged. Paste the file digest/readback. This pins the
      `flash-layout` requirements against the RP2354B build.

## Workflow follow-up

- Deferred by human ruling (bench fact, not a firmware finding): the DUT-UART
      byte-pass check — `uart_term.py xfer` in both directions while the
      function is `uart` — needs the far-end adapter's wires moved onto the
      debug lines. On the bench the wires were elsewhere, so the transfer lost
      every byte in both directions while `state()` read `uart`. Re-run it once
      the wires are switched; the `dut-uart-bridge` spec is unchanged and
      remains in force.

- Review the on-hardware evidence, then archive the change once the
  requirements are satisfied.
- Verify the archived spec set with `openspec validate --all`.
