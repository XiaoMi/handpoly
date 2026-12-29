# Proposal

## Why

A HAND board that stores no `/product/plugin.pkg` answers the daemon's package read with the
board error kind `path-unknown`. The daemon treats that board answer as the loss of the board's
control session, so every one-second sweep closes and reopens the control port, ends the board's
`repl:0` stream and makes attached channels and requests fail with `channel-offline: ... the
control session for this board ended before the request reached it`. A board that answered a read
has not been lost, and a board that publishes no package has nothing to re-read every second.

## What Changes

- Clarify `A lost board is dropped, not repaired` in `device-management`: the failure that drops a
  session is a failure without a board answer — a disappeared port, a failed open, or an exchange
  that ends without an answer from the board. A read the board answers with an error — including
  `path-unknown`, `unsupported-method` and `malformed-frame` — is a completed board answer and
  SHALL NOT by itself drop the control session. Every other rule of that requirement stays: the
  failed-write no-replay rule, the replug rule, the different-port rule and the warm-up's own
  control-failure rule.
- Extend `The package is read once per session` in `device-management`: one session judges the
  package once, and a `path-unknown` answer is that judgment for a board that publishes no file.
  Background cache fill and sweeps SHALL NOT issue a further package read on a session that has
  judged, `device list` and document-dependent requests SHALL keep treating the board as holding
  no cached package, a later `device.provision` that publishes and compares the package SHALL
  refresh the cache and judge the session without an extra read, and a new control session SHALL
  judge again. An explicit `device.read` of the package path SHALL keep reading the board on every
  request.
- Fix the daemon so it conforms: a board-answered read error returns its error to the caller and
  keeps the session, a transport read failure still drops and forgets it, and the per-session
  package judgment stops the repeated package read on a package-less board.

These three items are the complete scope. No control-link method, wire format, error kind, cached
package representation or IPC result changes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `device-management`: `A lost board is dropped, not repaired` narrows the session-dropping
  failure to a failure without a board answer; `The package is read once per session` counts a
  board-answered `path-unknown` as that session's one package judgment.

## Impact

- **Host:** `host/crates/daemon/src/control/mod.rs` (session turn serving, the answer path, the
  per-session package judgment and `package_needs_fill`), its unit suite
  `host/crates/daemon/src/control/tests.rs`, and the warm-sweep integration suite
  `host/crates/daemon/tests/serve_control/warm.rs`. `server.rs` needs no change: its sweep already
  asks `package_needs_fill` before reading.
- **Firmware:** none. The board's `path-unknown` answer is unchanged.
- **Compatibility:** daemon-internal behavior shared across Windows and Linux/macOS; no platform
  branch and no `cfg`-gated gap. No wire shape, dependency, error kind or public result changes.
- **Verification:** the daemon control unit suite, the serve-control warm-sweep suite and the
  repository host gates. Board behaviour on a package-less board requires a board; missing board
  runs stay unverified.
