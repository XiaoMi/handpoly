# Tasks

## 1. Narrow the two board-identity assertions

- [x] 1.1 In `crates/hand/tests/channel_commands.rs`, test
  `channel_ls_reports_a_plugin_degradation_after_install`, replace the unconditional
  "every row is `lock-1`" loop with the two assertions the host can actually support, and leave
  every other assertion in the test exactly as it is (the exit code, the `channels`+`warning` key
  set, and the warning naming both the deleted plugin document and the binding file):
  (a) the identity check runs on every host, not only when there are no rows: `device list --json`
  is asked, exactly one entry has `hw_id` equal to `HW_ID`, and that entry's `dut` is `lock-1` and
  its `configured` is `true`;
  (b) when `channel ls` answered rows, exactly one entry in that same `device list --json` answer
  has `online` true, and every row's `dut` equals that online entry's `dut`, so the rows are
  asserted to describe the one board that is bound instead of the configured board specifically;
  give that row assertion the message `the rows describe the bound DUT`;
  (c) when there are no rows, nothing is asserted about rows, as before. The retained exit-code and
  key-set assertions still assume at most one online HAND board, which the specification refuses
  above that (attribution is then `channel-attribution-ambiguous` and there is no `channels` object
  to read); this change does not address multi-board hosts.
  Keep each assertion's message saying what broke, and do not add tolerance anywhere else. The
  comment above the block must say why the rows need not be `lock-1`: the daemon binds whichever
  board is plugged in, and an unconfigured board is an implicit DUT under its `hw_id`.
  Verify: `env TMPDIR=/tmp cargo test -p hand --test channel_commands channel_ls_reports_a_plugin_degradation_after_install -- --exact 2>&1 | grep -Eq 'test result: ok\. 1 passed' && ! grep -q 'the bound DUT keeps its alias' crates/hand/tests/channel_commands.rs && grep -q 'the rows describe the bound DUT' crates/hand/tests/channel_commands.rs` exits 0.

- [x] 1.2 No other test in `crates/hand/tests/channel_commands.rs` asserts on any row of a result
  that a real daemon produced, and therefore on which board is attached. Audit that claim: list
  every `channel ls` and `device list`
  invocation in the file, say for each whether a stand-in daemon answers it or a real one does, and
  for each real one check whether the assertion depends on which board is attached. Report every
  spot that does, and fix it in the same narrowed way as task 1.1; report that there are none when
  that is the finding. Do not change tests answered by a stand-in, and do not touch any other file.
  Verify: `env TMPDIR=/tmp cargo test -p hand --test channel_commands 2>&1 | grep -Eq 'test result: ok\. [1-9][0-9]* passed'` exits 0.

## 2. Gates

- [x] 2.1 Every quality gate passes with the workstation's board still attached, so the failing
  condition is live while the suite runs. Record `./target/debug/hand device list --json` in the
  report as proof that the board was present.
  Verify: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && test -z "$(cargo doc --workspace --no-deps --document-private-items 2>&1 | grep -E '^(warning|error)')" && env TMPDIR=/tmp cargo test --workspace > /tmp/board-tests.log 2>&1; test $? -eq 0 && grep -q 'test result: ok' /tmp/board-tests.log && ! grep -q 'test result: FAILED' /tmp/board-tests.log` exits 0.
