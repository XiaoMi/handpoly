# Proposal

## Why

`channel_ls_reports_a_plugin_degradation_after_install` fails on a workstation whose only attached
board is unconfigured, because it asserts that *every* `channel ls` row is the configured
`lock-1` while the daemon legitimately binds the board that is actually plugged in. The failure is
about the test's assumption, not about the behaviour it covers, so a green workspace currently
depends on which hardware happens to be connected.

## What Changes

- That one test narrows its two board-identity assertions. The identity check moves out of the
  "no rows" branch and matches the board the binding was installed for by `hw_id`, so the binding is proved to keep its
  alias on every host. The row check becomes what actually holds: the rows describe the one board
  discovery reports online, so they carry that board's `dut` and not necessarily `lock-1`.
- Everything else the test pins stays: the `channels` + `warning` key set, the warning naming both
  the deleted plugin document and the binding file, and the exit code.
- No production code, no contract, no fixture and no specification changes: the observable behaviour
  of `channel ls` and `device list` is already correct, which is exactly why the assertion must move.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None: no requirement changes. The change declares `skip_specs: true`, because a test that asserted
more than the specification says is corrected to assert what the specification says — no behaviour
moves, so no spec should.

## Impact

`crates/hand/tests/channel_commands.rs` only.
