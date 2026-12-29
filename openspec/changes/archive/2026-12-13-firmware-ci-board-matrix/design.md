# Design

## Context

See `proposal.md` for motivation and scope. Current state:

- `firmware/cmake/board.cmake` requires every repository target under `firmware/boards/<board>/` to provide `<board>.h`, `board_config.h`, and `board_ctrl.c`.
- `firmware/tests/run_board_contract.sh` already discovers every complete board directory under `firmware/boards/*/` and runs the pure-C host contract suite (`test_board_ctrl.c` + `test_hand_ctrl_hooks.c`), without needing pico-sdk submodules or an ARM cross-compiler.
- `firmware/lib/pico-sdk/src/rp2_common/pico_standard_binary_info/standard_binary_info.c` automatically embeds `BINARY_INFO_ID_RP_PICO_BOARD` (`PICO_BOARD`) and supports `pico_set_program_name`, `pico_set_program_version`, and `pico_set_program_description` from CMake.
- `firmware/CMakeLists.txt` currently produces generic `hand-fw.elf` / `hand-fw.uf2` filenames and does not call `pico_set_program_version` or `pico_set_program_description`.
- `.github/workflows/firmware.yml` runs a single `jobs.firmware` job compiling only `-DPICO_BOARD=hand_rp2354b -DPICO_NO_PICOTOOL=1` and never invokes `firmware/tests/run_board_contract.sh`.

## Goals / Non-Goals

**Goals:**

- Automatically discover and compile every complete repository board under `firmware/boards/` in CI, plus run `firmware/tests/run_board_contract.sh` on every firmware PR/push.
- Preserve the stable GitHub Actions check name `firmware` regardless of how many boards exist in `firmware/boards/`.
- Qualify every built ELF/UF2 filename with its target board (`hand-fw-<board>.uf2`) and embed board id and version in RP2350 binary info to guard against cross-board flashing errors.
- Guarantee `HAND_BOARD_ID` and `hand_board.board_id` match the board's directory name (`PICO_BOARD`).

**Non-Goals:**

- Adding a second concrete target board (when added later, this workflow picks it up automatically with zero workflow edits).
- Installing `picotool` in CI or adding host-side `control-link` board identification.
- Changing `.github/workflows/host.yml` or path-trigger rules (`firmware/**`, `.github/workflows/firmware.yml`).

## Decisions

### D1 - Keep CMake target `hand-fw`, set `OUTPUT_NAME` to `hand-fw-${PICO_BOARD}`

Keep `add_executable(hand-fw ...)` and `MICROPY_TARGET hand-fw` unchanged, and add before `pico_add_extra_outputs(hand-fw)` in `firmware/CMakeLists.txt`:

```cmake
set_target_properties(hand-fw PROPERTIES OUTPUT_NAME "hand-fw-${PICO_BOARD}")
```

`pico_add_extra_outputs(hand-fw)` honors `OUTPUT_NAME`, producing `hand-fw-<board>.elf`, `hand-fw-<board>.uf2`, `.bin`, `.dis`, and `.map` without renaming internal CMake target references across `micropython.cmake` and `dap.cmake`.

Alternatives rejected:
- Renaming the CMake target itself to `hand-fw-${PICO_BOARD}`: forces propagating a dynamic target name through `micropython.cmake`, `dap.cmake`, and every `target_*` call with no extra user benefit.

### D2 - Embed program name, board, and version via `pico_binary_info` CMake helpers

Note: `pico_set_program_*` metadata and `OUTPUT_NAME` are independent of UF2 generation; with `PICO_NO_PICOTOOL=1` the build still embeds full binary info into the `.elf`, which is what CI inspects.

In `firmware/CMakeLists.txt`, call:

```cmake
pico_set_program_name(hand-fw "hand-fw-${PICO_BOARD}")
pico_set_program_version(hand-fw "${HAND_FW_VERSION}")
pico_set_program_description(hand-fw "HAND firmware for ${PICO_BOARD}")
```

Combined with pico-sdk's built-in `BINARY_INFO_ID_RP_PICO_BOARD` (`PICO_BOARD`), `picotool info -a` on either `.elf` or `.uf2` unambiguously shows the target board and firmware version. Because CI builds with `-DPICO_NO_PICOTOOL=1`, CI verifies the embedded binary-info strings directly from the built ELF (e.g., inspecting `hand-fw-${{ matrix.board }}.elf` with `strings` / `arm-none-eabi-objdump` on `.rodata`/binary-info sections).

### D3 - Enforce `board_name == HAND_BOARD_ID == hand_board.board_id` in the contract suite

In `firmware/tests/run_board_contract.sh`:
- Track the number of complete boards discovered and exit non-zero if `board_count == 0` (preventing an empty glob from succeeding silently).
- Pass `-DHAND_EXPECTED_BOARD_NAME=\"${board_name}\"` when compiling `firmware/tests/test_board_ctrl.c`.
- In `test_board_ctrl.c`, when `HAND_EXPECTED_BOARD_NAME` is defined, assert `strcmp(HAND_BOARD_ID, HAND_EXPECTED_BOARD_NAME) == 0` and `strcmp(hand_board.board_id, HAND_EXPECTED_BOARD_NAME) == 0`.

### D4 - Three-job CI pipeline with dynamic matrix and stable `firmware` gate job

Restructure `.github/workflows/firmware.yml` while keeping triggers (`pull_request` / `push` on `main`, paths `firmware/**` and `.github/workflows/firmware.yml`) and `permissions: contents: read` unchanged:

1. **`contract` job** (fast, no submodule checkout needed):
   - Discovers every directory `firmware/boards/<name>/` containing `<name>.h`, `board_config.h`, and `board_ctrl.c` (sorted, JSON-encoded into `outputs.boards`; fails if empty).
   - Runs `bash firmware/tests/run_board_contract.sh`.
2. **`build` job** (`needs: contract`, `strategy.fail-fast: false`, `matrix.board: ${{ fromJson(needs.contract.outputs.boards) }}`):
   - Checks out with `submodules: recursive` and installs `gcc-arm-none-eabi`.
   - Configures and compiles `cmake -S firmware -B build/${{ matrix.board }} -DPICO_BOARD=${{ matrix.board }} -DPICO_NO_PICOTOOL=1 && cmake --build build/${{ matrix.board }} -j`.
   - Asserts `build/${{ matrix.board }}/hand-fw-${{ matrix.board }}.elf` exists and contains the expected binary-info program name `hand-fw-${{ matrix.board }}`. UF2 generation is picotool-gated in pico-sdk 2.3.1 (`pico_add_extra_outputs` skips `pico_add_uf2_output` under `PICO_NO_PICOTOOL=1`), so CI asserts the board-qualified `.elf`; the UF2 filename comes from the same `OUTPUT_NAME` property and is verified locally with picotool (task 1.1).
3. **`firmware` gate job** (`needs: [contract, build]`, `if: always()`):
   - Succeeds iff both `needs.contract.result == 'success'` and `needs.build.result == 'success'`.
   - Preserves the single stable check name `firmware` so repository branch protection rules never need edits when boards are added or removed.

Alternatives rejected:
- Hardcoding board names in `.github/workflows/firmware.yml`: easy to forget when adding a new board under `firmware/boards/`.
- Making `jobs.firmware` itself the matrix job: changes the check name to `firmware (<board>)`, which breaks single-name required check rules whenever the board list changes.

### D5 - Update artifact path documentation

Update `README.md`, `README.zh-CN.md`, `firmware/README.md`, and the verification comment in `firmware/cmake/dap.cmake` from `hand-fw.uf2` / `hand-fw.elf` to `hand-fw-hand_rp2354b.uf2` / `hand-fw-hand_rp2354b.elf` (noting the `hand-fw-<board>.*` convention).

## Risks / Trade-offs

- [Changing output filenames from `hand-fw.uf2` to `hand-fw-<board>.uf2` breaks local developer scripts expecting `build/hand-fw.uf2`] → Clear one-line update documented in `README.md`, `README.zh-CN.md`, and `firmware/README.md`; prevents far worse wrong-board flashing mistakes once multiple boards exist.
- [A partially created board directory missing one of the three required files would be skipped by discovery] → Discovery explicitly checks for any subdirectory under `firmware/boards/` that is incomplete and fails the `contract` job rather than silently ignoring a broken board directory.
- [GitHub Actions matrix execution requires an actual PR/push to verify end-to-end] → Local tasks verify discovery logic, contract tests, `OUTPUT_NAME`, binary info strings, and YAML syntax; live GitHub Actions execution is recorded as a remote verification step rather than claimed locally (per `AGENTS.md`).

## Migration Plan

Drop-in build/CI upgrade. Local flashing commands switch from `build/hand-fw.uf2` to `build/hand-fw-hand_rp2354b.uf2` (or `build/hand_rp2354b/hand-fw-hand_rp2354b.uf2` with presets). Rollback is a single commit revert.
