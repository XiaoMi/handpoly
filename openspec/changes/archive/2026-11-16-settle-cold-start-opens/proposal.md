# Proposal — settle-cold-start-opens

## Why

A cold start loses a race nobody can see except under load. The daemon's reconciliation
opens each channel on a blocking worker and returns before any `Opened` event comes
back, because the event drain runs in a background task. A channel command that
reconciles itself - `ls`, `read`, `attach`, `send`, a lend - then reads the state rows
while all four slots are still `offline` with an open in flight, so the first command
after a daemon start reports every port unavailable although they open microseconds
later. Stress round 5 hit it once at 16 ms.

## What changes

- `ChannelManager::reconcile` for a state-reporting answer - `channel.list`,
  `channels()` and `channel.send` (the wait precedes its own lease and target checks) -
  waits, before returning, for the open attempts in flight on the bound lifecycle to stop
  being in flight (their `Opened` or failure applied), bounded at 300 ms. A reconciliation that
  finds no open in flight waits for nothing, and the wait creates no state: the three
  states, the `channel.list` members and the sixteen error kinds are untouched, and no
  `opening` state appears.
- `channel.read`, `channel.attach` and `channel.lend` perform no open-settle wait: their
  answers carry no channel state, a read of history is the same bytes whatever the port
  does, and an attach or lend that conflicts with a lease must still report
  `channel-lent` at once. A lend still
  awaits the close acknowledgements its acquisition requires, exactly as before. The
  background poll does not wait either.
- `release` and `release_owner` keep their recovery reconciliation without the wait, as
  the lease requirement already demands ("without waiting for capture to resume").
- An open that fails ends the wait immediately, with the same `offline` state and the
  same recorded detail it produced before - the detail the daemon's own status rows
  carry, which a `channel.list` row does not; the bound exists only for a port that
  neither opens nor fails.
- The keying is on the lifecycle's pending opens, not on only the opens one pass
  dispatched: the one-second poll can dispatch the cold-start opens a moment before a
  command arrives, and a per-pass key would leave that interleaving reporting `offline`.
  Nothing pending means nothing to wait for, which is why steady-state commands cost
  nothing.
- No IPC method, board protocol method, error kind, package or firmware change, and no
  change to the download path.

## Impact

- `crates/daemon/src/channel/manager.rs` (the wait, the notification, the split recovery
  entry point) and its in-file tests.
- `crates/daemon/src/channel/serial.rs`'s test-only fake backend gains an open gate, so a
  test can hold an open in flight and release it on purpose.
- `doc/design.md` §2 (the channel reconciliation bullet) and the manager's module
  documentation say which commands now wait and what the bound is.
