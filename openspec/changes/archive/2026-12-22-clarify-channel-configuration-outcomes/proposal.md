# Proposal

## Why

A verified package publish is not evidence that a new board carrier is live, and
successful capture is not evidence that every byte was observed. Silent UART
clamping, unhelpful description failures and incorrectly ordered firmware
channel declarations make those boundaries harder to understand and recover from.

## What Changes

- Clarify `device setup` success as a package written and verified, not a claim
  that board-carrier channels are usable. Its output and user documentation state
  that adding or changing a board carrier requires a board restart. Keep the
  existing setup result and report post-restart carrier refusals through the
  existing document-dependent error path, naming the channel, firmware reason
  and corrective action.
- **BREAKING** (behaviour): `stream.configure` refuses a `baud_rate` above the
  highest rate the peripheral can produce from its own clock as `invalid-params`
  naming `baud_rate`, with the previous stream configuration retained. This deliberately replaces the current
  `control-link` scenario that promises silent clamping.
- Reword `board.describe` failures without changing their failure behaviour or
  error kinds: `unsupported-method` explains that channel description needs a
  firmware upgrade; a timeout or other non-description answer explains that the
  board description could not be obtained and the connection/board state needs
  checking.
- Fix firmware `board.describe` emission to merge built-in channels and carriers
  in locator order: word lexicographically, then number numerically. This is
  conformance to the existing spec, not a new ordering contract.
- Documentation only: state in `README.md`, `README.zh-CN.md` and appropriate CLI
  help that capture is best-effort, may lose data, and successful recording does
  not imply complete data. Do not insert a notice into raw byte output or change
  capture/recording behaviour.

These five items are the complete scope. No control-link method, channel data
format or channel lifecycle is added or extended.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `device-management`: setup output distinguishes confirmed package publication
  from board-carrier usability and states the board-restart requirement while
  retaining its existing four-field result.
- `control-link`: the `Stream configuration` hardware-limit scenario refuses an
  impossible rate instead of silently clamping it.
- `channel-management`: description failures give the appropriate upgrade or
  connection/board-state guidance; an existing carrier-refusal error includes
  the next corrective action.

Ordering already has an owning requirement and needs no delta. Capture limits
are documentation-only clarification of existing bounded history, dropped
stream data and unobserved intervals, not a new runtime requirement.

## Impact

- **Host:** `host/crates/hand/src/setup.rs` and `output/`, the daemon's
  `channel/manager/` description diagnostics and carrier-refusal hint, and their
  existing command/manager tests. Reuse `control::DescribeError`'s wire kind
  before it is reduced to text; add no public error kind or result member.
- **Firmware:** `firmware/port/ctl_proto.c` and the UART hardware boundary in
  `swd_uart_hw*`/`swd_uart_bridge*`; the existing stream vector checker gains the
  refusal case, and the ordering fix is build-verified only.
- **Documentation:** both root READMEs, appropriate help in
  `host/crates/hand/src/cli.rs`, and the existing setup/carrier user manual where
  it describes publication and recovery.
- **Compatibility:** host wording and diagnostics are shared across Windows and
  Linux/macOS; firmware rejection and ordering are board behaviours independent
  of the host platform. A formerly silently clamped control-stream request now
  fails; no wire shape or dependency changes.
- **Verification:** focused host suites, repository host gates, firmware CMake
  build and focused protocol verification. Actual UART preservation and carrier
  boot/refusal behaviour require a board; missing board checks stay unverified.
