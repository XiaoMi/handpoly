# Proposal

## Why

Firmware CI (`.github/workflows/firmware.yml`) still compiles only a hardcoded `hand_rp2354b` target without running the pure-C board contract test suite, and every board currently produces an identically named `hand-fw.uf2` without program-version binary info. Automatically discovering and verifying every board under `firmware/boards/` in CI while tagging built artifacts and RP2350 binary info with the target board id prevents uncompiled targets from landing and reduces the risk of flashing the wrong board's image onto incompatible hardware.

## What Changes

- **Per-board output naming and binary-info identity**:
  - Set `hand-fw`'s output filename to `hand-fw-${PICO_BOARD}` (`hand-fw-<board>.uf2`, `hand-fw-<board>.elf`) in `firmware/CMakeLists.txt`, and populate `pico_set_program_name`, `pico_set_program_version`, and `pico_set_program_description` with `${PICO_BOARD}` and `${HAND_FW_VERSION}` (complementing pico-sdk's built-in `BINARY_INFO_ID_RP_PICO_BOARD`).
  - Pass `-DHAND_EXPECTED_BOARD_NAME=\"${board_name}\"` from `firmware/tests/run_board_contract.sh` into `firmware/tests/test_board_ctrl.c` so `HAND_BOARD_ID` and `hand_board.board_id` are verified to match the board's directory name (`PICO_BOARD`).
  - Update artifact filename examples in `README.md`, `README.zh-CN.md`, `firmware/README.md`, and `firmware/cmake/dap.cmake`.
- **Multi-board CI matrix and contract gate (`.github/workflows/firmware.yml`)**:
  - Add a `contract` job that discovers every complete repository board directory under `firmware/boards/*/` (failing if zero complete boards exist), emits the JSON board matrix, and executes `bash firmware/tests/run_board_contract.sh`.
  - Add a matrix `build` job over every discovered board, configuring and building `firmware/` in an isolated `build/${{ matrix.board }}` directory and verifying that the board-qualified `hand-fw-${{ matrix.board }}.elf` is produced with the board id present in its binary metadata (UF2 generation is picotool-gated under CI's `PICO_NO_PICOTOOL=1`; its board-qualified filename comes from the same `OUTPUT_NAME` and is verified locally with picotool).
  - Keep a lightweight final `firmware` gate job aggregating `contract` and `build` so the stable status check name `firmware` never changes as new boards are added.
- Adding a second concrete target board and host-side `control-link` board identification remain explicitly out of scope.

## Capabilities

### New Capabilities

<!-- None: this change extends existing `ci-pipeline` and `mcu-target` capabilities for multi-board verification and artifact identification. -->

### Modified Capabilities

- `ci-pipeline`: expand the firmware workflow from compiling only `hand_rp2354b` to running the board-control contract tests and compiling every repository-owned board under `firmware/boards/` from a clean checkout.
- `mcu-target`: require built firmware artifacts to carry the target board name in output filenames (`hand-fw-<board>.uf2` / `.elf`), embed the board id and firmware version in RP2350 binary info, and match `HAND_BOARD_ID` to the board directory / `PICO_BOARD`.

## Impact

- **CI**: `.github/workflows/firmware.yml`.
- **Build & tests**: `firmware/CMakeLists.txt`, `firmware/cmake/dap.cmake`, `firmware/tests/run_board_contract.sh`, `firmware/tests/test_board_ctrl.c`.
- **Docs**: `README.md`, `README.zh-CN.md`, `firmware/README.md`.
- **Specifications**: `openspec/specs/ci-pipeline/spec.md`, `openspec/specs/mcu-target/spec.md`.
- **Unchanged**: `host/`, `openspec/fixtures/`, firmware runtime behavior, MicroPython APIs, and flash layout.
