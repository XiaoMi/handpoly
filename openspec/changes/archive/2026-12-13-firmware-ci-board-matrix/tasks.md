# Tasks

## 1. Per-board artifact naming and binary-info identity

- [x] 1.1 Update `firmware/CMakeLists.txt` (design D1, D2) to set `OUTPUT_NAME "hand-fw-${PICO_BOARD}"` on `hand-fw` before `pico_add_extra_outputs(hand-fw)`, and add `pico_set_program_name(hand-fw "hand-fw-${PICO_BOARD}")`, `pico_set_program_version(hand-fw "${HAND_FW_VERSION}")`, and `pico_set_program_description(hand-fw "HAND firmware for ${PICO_BOARD}")`. Update artifact filename references in `README.md`, `README.zh-CN.md`, `firmware/README.md`, and `firmware/cmake/dap.cmake` (design D5). Verify clean build produces `build/hand_rp2354b/hand-fw-hand_rp2354b.elf` and `build/hand_rp2354b/hand-fw-hand_rp2354b.uf2` with 0 warnings, and verify binary info contains `hand-fw-hand_rp2354b`, `hand_rp2354b`, and `HAND_FW_VERSION` (via `picotool info -a` if available, plus `strings` on the built `.elf`).
- [x] 1.2 Update `firmware/tests/run_board_contract.sh` and `firmware/tests/test_board_ctrl.c` (design D3): fail `run_board_contract.sh` if zero complete board directories or any incomplete subdirectory under `firmware/boards/` is found, pass `-DHAND_EXPECTED_BOARD_NAME=\"${board_name}\"`, and assert `HAND_BOARD_ID` and `hand_board.board_id` equal `HAND_EXPECTED_BOARD_NAME` in `test_board_ctrl.c`. Verify `bash firmware/tests/run_board_contract.sh` passes, and run a negative check with a mismatched `-DHAND_EXPECTED_BOARD_NAME=\"wrong_board\"` confirming the check fails cleanly.

## 2. Multi-board GitHub Actions firmware CI matrix

- [x] 2.1 Update `.github/workflows/firmware.yml` (design D4) while preserving path triggers (`firmware/**`, `.github/workflows/firmware.yml`) and `permissions: contents: read`: add `contract` job (auto-discover complete board directories under `firmware/boards/*/` into sorted JSON output `boards`, fail on empty or incomplete board directory, run `bash firmware/tests/run_board_contract.sh`), matrix `build` job over `fromJson(needs.contract.outputs.boards)` compiling each board in `build/${{ matrix.board }}` and verifying `hand-fw-${{ matrix.board }}.elf` and the binary-info program-name string (UF2 is picotool-gated under `PICO_NO_PICOTOOL=1`; its board-qualified filename shares the same `OUTPUT_NAME` and is verified locally with picotool in task 1.1), and final `firmware` gate job aggregating `contract` and `build`. Verify YAML validity and locally execute the exact discovery command and build/assertion steps against `firmware/boards/hand_rp2354b`.

## 3. Formatting and validation

- [x] 3.1 Verify `clang-format --dry-run -Werror` passes on modified C files, run `bash firmware/tests/run_board_contract.sh`, run clean build matching CI (`cmake -S firmware -B build/hand_rp2354b -DPICO_BOARD=hand_rp2354b -DPICO_NO_PICOTOOL=1 && cmake --build build/hand_rp2354b -j`), and run `openspec validate --all --strict`. Report that remote GitHub Actions matrix execution requires a pushed PR/branch to verify end-to-end.

## Workflow follow-up

- [x] Verify the `contract`, `build (hand_rp2354b)`, and `firmware` jobs pass on GitHub Actions after pushing the PR.
- [x] Archive the change after review and run `openspec validate --all --strict`.
