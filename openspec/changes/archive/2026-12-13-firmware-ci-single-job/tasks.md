# Tasks

## 1. Workflow

- [x] 1.1 Rewrite `.github/workflows/firmware.yml` to a single `firmware` job: checkout with recursive submodules, install `gcc-arm-none-eabi` toolchain once, inline board discovery (find + `<board>.h`/`board_config.h`/`board_ctrl.c` completeness check, failing with `error::no board directory under firmware/boards/` and `error::incomplete board directory ...`), then a failure-accumulating loop that configures `-DPICO_BOARD=<board> -DPICO_NO_PICOTOOL=1` and builds each board into an isolated `build/<board>`, asserts `hand-fw-<board>.elf` exists and `strings` it for the `hand-fw-<board>` program name, prints a per-board outcome summary, and exits nonzero if any board failed. Remove the `contract` and `firmware` gate jobs, the matrix strategy, and `needs`/`outputs` wiring; keep triggers, path filters, and `permissions: contents: read` unchanged.
- [x] 1.2 Negative check: with a sandboxed empty `firmware/boards/` and with an incomplete board directory, the discovery step fails naming the problem; with one board's configure forced to fail, the loop still builds the remaining boards and the job reports every outcome before failing.

## 2. Suite deletion

- [x] 2.1 Delete `firmware/tests/run_board_contract.sh`, `firmware/tests/test_board_ctrl.c`, and `firmware/tests/test_hand_ctrl_hooks.c`; confirm no remaining reference to them or to `-DHAND_EXPECTED_BOARD_NAME` outside `openspec/` history.

## 3. Specs and docs

- [x] 3.1 Sync the `ci-pipeline` delta (single-job verification requirement; scoped-input scenarios without contract-suite wording) and the `mcu-target` delta (identity requirement keeps board-qualified filenames and binary info only) at archive time.
- [x] 3.2 Confirm `README.md`, `README.zh-CN.md`, and `firmware/README.md` reference no deleted file (grep `run_board_contract`, `test_board_ctrl`, `test_hand_ctrl_hooks`, `contract suite`); adjust only if a reference exists.

## 4. Verification

- [x] 4.1 CI-parity clean build per discovered board in a fresh directory with `-DPICO_NO_PICOTOOL=1`, asserting `hand-fw-<board>.elf` and the program-name string, 0 warnings.
- [x] 4.2 Workflow follow-up: verify the single `firmware` job passes on GitHub Actions after pushing the PR, then tick this box.
- [x] 4.3 Run `openspec validate --all --strict` at archive.
