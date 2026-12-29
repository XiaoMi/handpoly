# Tasks

## 1. The pico2 board definition

- [x] 1.1 Create `firmware/boards/pico2/pico2.h` (design D1: `PICO_PLATFORM rp2350`, `PICO_RP2350A 1`, W25Q080 stage 2, QSPI CLKDIV 2, 4 MB flash, no `PICO_DEFAULT_*`), `firmware/boards/pico2/board_config.h` (design D2, D4: id `"pico2"`, GPIO count 30U, rail count 0U, mux count 0U, flash 4 MB, heap 160 KiB, SWCLK/SWDIO 16/17, DUT UART index 0 TX 16 RX 17 USE_AUX 0), and `firmware/boards/pico2/board_ctrl.c` (design D2, D3: NULL rail/mux tables with zero counts pinned by `static_assert`, `reserved_pins` = 16, 17, 24, 25, 29). Verify `cmake -S firmware -B build/pico2 -DPICO_BOARD=pico2 -DPICO_NO_PICOTOOL=1 && cmake --build build/pico2 -j` exits 0 with 0 compiler warnings and produces `build/pico2/hand-fw-pico2.elf` whose binary info names the program `hand-fw-pico2`. UF2 output is gated on picotool in pico-sdk 2.3.1, so this CI-shape build produces no `.uf2`: `hand-fw-pico2.uf2` (same board-qualified `OUTPUT_NAME` stem) is verified only where picotool exists and is unverified on a machine without picotool (installing picotool is forbidden).
- [x] 1.2 Delete `firmware/CMakePresets.json` (design D5: the preset mechanism has zero references in specs, CI, docs and `AGENTS.md`; the board↔build-directory binding becomes a documented convention backed by board-qualified artifact names). Verify the CI-shape build of each board (`cmake -S firmware -B build/<board> -DPICO_BOARD=<board> -DPICO_NO_PICOTOOL=1 && cmake --build build/<board> -j` for `hand_rp2354b` and `pico2`) produces that board's `hand-fw-<board>.elf` (UF2 as in task 1.1), and no reference to `--preset` or `CMakePresets` remains in the repository outside archived changes.

## 2. Documentation

- [x] 2.1 Update the flashing docs — `README.md`, `README.zh-CN.md`, `firmware/README.md` — to list both boards' artifacts (`hand-fw-hand_rp2354b.uf2`, `hand-fw-pico2.uf2`) and their build commands (`cmake -S firmware -B build/<board> -DPICO_BOARD=<board>`), and add a `pico2` board note to `firmware/docs/hand-module.md` (no rails, no muxes: empty `hand.power.names()` / `hand.mux.names()`, debug-function select as the only switch, reserved pads 16/17/24/25/29). Verify every command path in the docs names a produced artifact — the board-qualified `hand-fw-<board>.elf` of each documented build command on a machine without picotool; the `.uf2` twins are produced where picotool exists (task 1.1).

## 3. On-board verification (pico2)

- [x] 3.1 Flash `build/pico2/hand-fw-pico2.uf2` and verify the data store on the 4 MB part (spec: `file-store`, `flash-layout`; design D7): store a file through the control link and read it back; perform a BOOTSEL drag-and-drop reflash, confirm the firmware boots the new image, and read the stored file back unchanged (the data region survives on the 4 MB layout). If no board is attached, state that this task is unverified.

## 4. Formatting and validation

- [x] 4.1 Run `clang-format` on the new C/H files per the root `.clang-format`, and `openspec validate --all --strict` for the change's deltas.

## Workflow follow-up

- Push the branch and confirm the firmware workflow's single job reports `hand_rp2354b: pass` and `pico2: pass` (CI re-checks discovery, artifact names and binary info for both boards).
- Archive the change after review and run `openspec validate --all --strict`.
