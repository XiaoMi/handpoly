# Proposal

## Why

The firmware CI carries three jobs and a dynamic matrix to build, today, one board. The `contract` job duplicates board discovery that the pure-C suite (`firmware/tests/run_board_contract.sh`) reimplements again, and the suite is the only reason CI needs a second discovery implementation and a submodule-free fast lane. Per owner direction the host-side firmware test series is dropped outright: firmware behavior verification returns to "state the build or board run", and CI collapses to a single job that builds every discovered board.

## What Changes

- **BREAKING**: Delete the firmware contract test series — `firmware/tests/run_board_contract.sh`, `firmware/tests/test_board_ctrl.c`, `firmware/tests/test_hand_ctrl_hooks.c`. There is no replacement: board-directory ↔ `HAND_BOARD_ID` ↔ `hand_board.board_id` consistency and `hand_ctrl.c` hook behavior are no longer mechanically checked anywhere.
- Collapse the firmware workflow from three jobs (`contract` → matrix `build` → `firmware` gate) to one `firmware` job that discovers every complete board under `firmware/boards/`, configures and compiles each into an isolated `build/<board>`, asserts the board-qualified `.elf` and its binary-info program name, and reports every board's outcome before failing (no fail-fast).
- The stable required check stays `Firmware CI / firmware` — now the job itself, not a gate job.
- Remove the `-DHAND_EXPECTED_BOARD_NAME` identity-check scaffolding that existed to feed the deleted suite.
- Spec deltas: `ci-pipeline` rewritten for the single-job shape (no contract suite, no matrix, no gate job); `mcu-target` drops the contract-check scenario and the unenforced identity-equality SHALL clause.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `ci-pipeline`: the firmware workflow verifies every repository board in one job — discovery, configure, compile, per-board artifact assertions, full-outcome reporting; the contract test suite and the three-job topology disappear from the requirement set.
- `mcu-target`: board identity consistency is no longer contract-checked; the built-artifact identity requirement keeps board-qualified filenames and binary info only.
