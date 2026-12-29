# Tasks

This change is a test-only structural refactor: `skip_specs: true`, no production or specification edits. Targets and rules come from `design.md` D1–D8. `crates/hand/tests/download.rs`, `crates/test-support/` and `doc/testing.md` are read-only because `cover-download-on-windows` owns them.

## 1. Baseline and assertion inventory

- [x] 1.1 Re-measure the checkout: per-file counts of `#[test]`/`#[tokio::test]` under `crates/`, workspace total, and the fixed inputs (`download.rs` 45, `hand-test-support` 18). Confirm the design table still matches. Verify: the reported Now column equals the measurement and the workspace total is 1019; if `cover-download-on-windows` changed its files first, record the new numbers and adjust only the slack, not the ≤500 limit.
- [x] 1.2 Build the assertion inventory for every file in trim scope: each case's assertions, the planned table it joins, and for each deletion the surviving test that asserts the same specification scenario. Verify: every removed case has a named survivor outside `download.rs`/`test-support`, and no scenario is marked obsolete without asking the user.

## 2. `contracts` (42 → 24)

- [x] 2.1 Merge same-value shape and constant families in `crates/contracts/src/channel.rs` (17 → 9) and `device.rs` (13 → 7) into table-driven tests, keeping wire-name and exact-JSON assertions. Verify: `cargo test -p hand-contracts` exits 0 and those two files count 9 and 7 tests.
- [x] 2.2 Fold `error.rs` (6 → 3) and `rpc.rs` (3 → 2) by error/response family, leaving `status.rs` and `lib.rs` unchanged. Verify: `cargo test -p hand-contracts` exits 0, the inventory from 1.2 is updated, and `crates/contracts` counts 24 tests.

## 3. `control-link` (120 → 45)

- [x] 3.1 Collapse the canonical byte vectors in `crates/control-link/tests/vectors.rs` (50 → 20) by method family while keeping every fixture comparison and exact encoded byte assertion. Verify: `cargo test -p hand-control-link --test vectors` exits 0 and the file counts 20 tests.
- [x] 3.2 Merge the decode-rejection and key-order families in `src/message.rs` (20 → 8), `src/cbor.rs` (12 → 5) and `src/frame.rs` (11 → 4) into error tables. Verify: `cargo test -p hand-control-link` exits 0 and each file meets its count.
- [x] 3.3 Merge `src/link.rs` (9 → 3), `src/path.rs` (8 → 2), `src/cobs.rs` (7 → 2) and `src/serial.rs` (3 → 1). Verify: `cargo test -p hand-control-link` exits 0 and `crates/control-link` counts 45 tests.

## 4. `daemon` unit (386 → 137)

- [x] 4.1 `crates/daemon/src/channel/config.rs` (69 → 20): one table per load/validate/write rule, preserving error kind, message and hint assertions. Verify: `cargo test -p hand-daemon --lib` exits 0 and the file counts 20 tests.
- [x] 4.2 `crates/daemon/src/channel/manager.rs` (68 → 26): keep one test per distinct lifecycle scenario; merge only same-harness parameter variants, never two independent reconcile sequences. Verify: `cargo test -p hand-daemon --lib` exits 0 and the file counts 26 tests.
- [x] 4.3 `crates/daemon/src/plugin.rs` (57 → 18): merge document/download validation families into tables, keeping each rejection's message and naming assertion. Verify: `cargo test -p hand-daemon --lib` exits 0 and the file counts 18 tests.
- [x] 4.4 `crates/daemon/src/control.rs` (49 → 16): merge selector and refusal families, keeping request/answer ordering assertions. Verify: `cargo test -p hand-daemon --lib` exits 0 and the file counts 16 tests.
- [x] 4.5 Merge `repl.rs` (24 → 8), `discovery.rs` (23 → 8), `identity.rs` (16 → 6) and `endpoint.rs` (16 → 7) by family. Verify: `cargo test -p hand-daemon --lib` exits 0 and each file meets its count.
- [x] 4.6 Merge the remaining unit families: `attribution.rs` (14 → 5), `ring.rs` (13 → 5), `worker.rs` (11 → 4), `plugin_package.rs` (10 → 4), `log.rs` (9 → 4), `paths.rs` (4 → 3), leaving `server.rs` (2) and `time.rs` (1). Verify: `cargo test -p hand-daemon --lib` exits 0 and `daemon` unit totals 137.

## 5. `daemon` integration (145 → 77)

- [x] 5.1 `crates/daemon/tests/serve_control.rs` (78 → 42): merge request/response families that share one daemon fixture; keep separate tests where a case owns its own teardown or ordering. Verify: `cargo test -p hand-daemon --test serve_control` exits 0, the file counts 42 tests, and each merged test still performs its checked shutdown.
- [x] 5.2 Merge `serve_channel.rs` (21 → 10) and `serve_lease.rs` (16 → 8) under the same one-fixture rule. Verify: `cargo test -p hand-daemon --test serve_channel --test serve_lease` exits 0 and the files meet their counts.
- [x] 5.3 Merge `serve_device.rs` (8 → 4), `serve.rs` (7 → 4), `windows_slow_dispatch.rs` (6 → 3) and `common/mod.rs` (4 → 2), leaving `env_paths.rs` (2 → 1) and the three single-test files. Verify: `cargo test -p hand-daemon --tests` exits 0 and `daemon` integration totals 77.

## 6. `hand` unit (66 → 32)

- [x] 6.1 Merge `crates/hand/src/client.rs` (17 → 8) and `src/output.rs` (11 → 6) by request/stream family, keeping byte-exact and closed-pipe assertions. Verify: `cargo test -p hand --lib` exits 0 and both files meet their counts.
- [x] 6.2 Merge `attach.rs` (10 → 5), `spawn.rs` (9 → 4), `console_mode.rs` (5 → 2), `cli.rs` (4 → 2), `status.rs` (4 → 2), `download.rs` (4 → 2), `setup.rs` (2 → 1), applying the deletion list from the inventory for getter-only cases. Verify: `cargo test -p hand --lib` exits 0 and `hand` unit totals 32.

## 7. `hand` integration (197 → 86, excluding `download.rs` and `process_lifecycle.rs`)

- [x] 7.1 Merge `channel_commands.rs` (24 → 9) and `device_setup.rs` (23 → 9) by subcommand and error kind. Verify: `cargo test -p hand --test channel_commands --test device_setup` exits 0 and both files meet their counts.
- [x] 7.2 Merge `call.rs` (15 → 6), `channel_attach.rs` (13 → 5), `channel_attach_raw.rs` (12 → 4) and `cli_shape.rs` (10 → 4). Verify: `cargo test -p hand --tests` exits 0 and each file meets its count.
- [x] 7.3 Merge `plugin_info.rs` (10 → 3), `output_modes.rs` (9 → 3), `plugin_check.rs` (8 → 3) and `device_status.rs` (6 → 2). Verify: `cargo test -p hand --tests` exits 0 and each file meets its count.
- [x] 7.4 Merge `lock_claim.rs` (5 → 2), `daemon_start.rs` (4 → 2), `skill_manual.rs` (4 → 1), `daemon_status_stop.rs` (4 → 1), `device_list.rs` (3 → 1) and `foreground.rs` (2 → 1), leaving `recovery.rs` and `windows_device.rs` unchanged. Verify: `cargo test -p hand --tests` exits 0 and `hand` integration excluding `download.rs` totals 86.
- [x] 7.5 Keep host-distinct cases one per behavior while merging same-host variants: `windows_console.rs` (8 → 3), `windows_daemon.rs` (6 → 2), `windows_attach.rs` (5 → 2), `windows_skill.rs` (4 → 1). Verify: on native Windows, `cargo test -p hand --test windows_console --test windows_daemon --test windows_attach --test windows_skill` exits 0 and each file meets its count; unexecuted hosts remain not verified.

## 8. Scenario coverage cross-check

- [x] 8.1 Append the final per-file before/after table and an assertion-disposition section to `design.md`; confirm every merged or removed case's assertions are still executed or explicitly duplicated by the survivor named in 1.2. Verify: no inventory row lacks a survivor and the measured per-file counts match the appended table.
- [x] 8.2 Screen requirement coverage: for each capability requirement, confirm a surviving test exists, and check the two deleted tests against their survivor; record the screen in `design.md`. A requirement with no remaining test stops completion and is reported as a spec gap instead of being marked covered. Verify: every capability has covering tests and the two deletions name `contracts/src/lib.rs::wire_names_are_namespaced_and_stable`; the screen is recorded under Appendix C.

## 9. Whole-workspace gates and count

- [x] 9.1 Count `#[test]`/`#[tokio::test]` functions under `crates/` and confirm the workspace total is at most 500 and matches the design total within reported deviations. Verify: the counted number and the per-area split are stated in ordinary prose; `download.rs` and `hand-test-support` are unchanged by `git diff`.
- [x] 9.2 Run the native gates on Windows: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo doc --workspace --no-deps --document-private-items`. Verify: all four exit 0 on the tested checkout and the host, the checkout and outcomes are reported normally.
- [x] 9.3 Run the same four gates on native Linux with `TMPDIR=/tmp`. Verify: all four exit 0, and any Linux-only case still executes; a host that was not run remains not verified rather than passed.
- [x] 9.4 Review the diff for preserved business assertions, checked teardown per sandbox, untrimmed platform-distinct cases, and the untouched `download.rs`/`test-support`/`doc/testing.md` boundary. Verify: `openspec validate trim-test-suite --strict` and `git diff --check` pass, and no production, fixture or specification file appears in the diff. Evidence: independent review rounds r1-r3 plus final review r4 (`C:\tmp\team\review-r4.md`, PASS WITH NITS, snapshot `8709A288...`) and verification (`C:\tmp\team\verify-r4.md`, 469 cases, both hosts, one critical that was this unchecked box). Its nits were closed in `inventory.md`, and its one code suggestion (two panic messages printing `{case}` literally, `channel_attach_raw.rs:614/818`) was fixed with `unwrap_or_else(|error| panic!)`, which also kept clippy clean. After that two-line fix the four gates pass on both hosts on the final tree (`git diff` SHA256 `2611324CEBF3FBF6C53A75522117770093B793A8C0A77D0A8D37EB35FE5D3E0B`, 65 modified files, 469 tests); `openspec validate trim-test-suite --strict` and `git diff --check` pass; the diff contains test code only, with `download.rs`, `test-support`, `doc/testing.md` and `openspec/specs/` untouched. The two-line fix was gate-verified but not re-reviewed by an independent agent, and this is the residual gap recorded here rather than covered by a further round.

## Workflow follow-up

- Human review determines acceptance; a checked task list does not replace the required native Windows/Linux runs.
- No archive, commit, push or merge without explicit user instruction.
- Add the suite-size and scenario-preservation note to `doc/testing.md` after `cover-download-on-windows` archives; the deferral covers only that documentation section, not any required host check.
