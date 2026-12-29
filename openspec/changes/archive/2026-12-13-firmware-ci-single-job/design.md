# Design

## Context

`firmware-ci-board-matrix` (archived, in flight on PR #7) introduced a three-job firmware workflow: a submodule-free `contract` job that discovers boards and runs the pure-C suite, a dynamic matrix `build`, and a stable `firmware` gate. The suite (`run_board_contract.sh` + `test_board_ctrl.c` + `test_hand_ctrl_hooks.c`, born in the merged board-descriptor change) owns two discovery implementations' worth of duplication with the workflow's discovery step. Owner direction for this change: one job, build all boards, delete the suite outright, no replacement identity check.

## Goals / Non-Goals

- Goals: single-job firmware CI with per-board isolation of build directories and full-outcome reporting; deletion of the contract test series and its spec content; zero duplication between discovery sites.
- Non-Goals: no runtime identity assertion in firmware (owner ruled 不设防); no replacement test series; no change to the host workflow; no change to triggers, path filters, or permissions; no rework of the archived `firmware-ci-board-matrix` record (this change supersedes its job topology by normal flow).

## Decisions

- **D1 — Single job replaces the three-job topology.** One job `firmware` (check name `Firmware CI / firmware`, unchanged from the gate it replaces): checkout with recursive submodules, install the toolchain once, discover boards inline (same completeness rules as today's `contract` step), then configure and compile each board into an isolated `build/<board>` and assert `hand-fw-<board>.elf` exists and embeds the program-name string. The gate job disappears; the job is its own stable required check.
- **D2 — Failure aggregation preserves the matrix's visibility value.** The build loop accumulates failures and reports every board's outcome (per-board pass/fail summary lines) before exiting nonzero — one broken board never hides another, which was the point of `strategy.fail-fast: false`.
- **D3 — Suite deleted, not disabled.** All three test files and `-DHAND_EXPECTED_BOARD_NAME` scaffolding are removed. `hand_ctrl.c` behavior verification reverts to the repo default for the firmware half: state the build or board run that verified a change. The `mcu-target` identity-equality SHALL clause dies with its only enforcement; board definitions still declare `HAND_BOARD_ID` (it feeds `hand_board.board_id` at runtime), it is simply no longer cross-checked against the directory name.
- **D4 — Discovery lives only in the workflow.** With the suite gone, the inline discovery step (find + completeness check + failure naming) is the single implementation; no shared script is extracted for one call site.
- **D5 — Landing.** Implemented via the normal flow (gates, archive as `2026-12-13-firmware-ci-single-job`), then the resulting commit is amended into PR #7's CI commit so the PR carries one coherent `ci(firmware)` commit plus the resource-API commit from PR #6. PR #6 is untouched: its test hunks are correct for its own record and become moot only when this change's deletion merges.

## Risks / Trade-offs

- Identity consistency (`HAND_BOARD_ID` / `hand_board.board_id` vs directory) has no mechanical check anywhere; a misdeclared board compiles green and misidentifies itself at runtime. Accepted by owner decision.
- `hand_ctrl.c` hook behavior has no automated regression coverage. Accepted by owner decision.
- Serial per-board builds on one runner trade matrix parallelism for simplicity; with the current single board the total wall time is unchanged.
