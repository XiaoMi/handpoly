# Proposal

## Why

`hand channel ls` reports what a channel is - its locator, alias, transport and state -
but nothing about what it is doing. An agent or an operator watching a DUT cannot tell an
idle channel from one streaming at full speed without attaching to it and counting bytes
by hand, and every such attachment is another client the daemon has to serve. A rate over
a short rolling window answers that question from the listing alone.

## What Changes

- The daemon keeps, per channel and per direction, the bytes moved during a fixed
  three-second rolling window. The window is a constant of the daemon's channel manager;
  nothing configures it.
- `channel.list` rows carry two new members, `tx_bytes_per_sec` and `rx_bytes_per_sec`,
  as integers: the bytes inside the window divided by the window's width. A `capturing`
  row carries both numbers; a `lent` or `offline` row carries `null`, because the daemon
  observed nothing of a port it does not hold.
- `hand channel ls` prints two new columns, `TX` and `RX`, with human-readable values in
  `B/s`, `KiB/s` or `MiB/s`, and `N/A` in a row that carries no rate. `--json` prints the
  two members on every row.
- Received bytes count once, where captured bytes enter a channel, whether the channel is
  a serial port or a control-link stream; written bytes count on a successful write, by
  the count the write reports: a `channel send`, an attachment's input and a REPL
  exchange's write on `repl:0` all count, each exactly once and at the instant its write
  returned. Counting is independent of the capture ring: bytes the ring has already
  evicted still count.
- The window is cleared whenever a channel stops being `capturing` and whenever a new open
  attempt starts on a channel that never left `capturing` - a control-link stream channel
  that reopens in place - so a rate never mixes two port sessions and never spans an
  interval the daemon did not observe.
- The two members are optional on the wire. A row from an older running daemon without
  them reads as absent, renders as `N/A` and `null`, and the command still exits `0`.
- Not in scope: UTC timestamps on log lines or captured data; a `--watch` mode; any CLI
  flag, IPC parameter, cumulative counter, configuration file or document setting for the
  window; any change to the firmware or to the control link.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `channel-management`: Channel listing gains the `TX` and `RX` columns and the two JSON
  members, and its lent-row scenario reports no throughput; new requirements fix the
  window, the rate, what counts - including a REPL exchange's write - the clearing rule,
  rows without a rate and the optional wire form; "Answers without state and recovery paths
  skip the open-settle wait" is reworded so the two new members are permitted.
- `skill-manual`: the clause that says a channel's `transport` is the only fact beyond
  its name and state the host reports now also names its throughput rate.

## Impact

- `host/crates/contracts/src/channel/`: `ChannelEntry` gains two optional members; the
  contracts tests that pin the exact row JSON are updated to pin the present and the
  absent form.
- `host/crates/daemon/src/channel/`: a new window module; the worker and the control-link
  stream route carry the instant of each read with the event; the manager counts received
  and written bytes, clears the window when a channel stops capturing and when a new open
  attempt starts, and fills the two members of a `channel.list` row.
- `host/crates/daemon/src/control/`: a successful REPL exchange write reports its accepted
  count and the instant it returned to the stream's bound channel route, and nothing else
  of the control session or the exchange changes; `host/crates/daemon/src/repl/` is
  untouched.
- `host/crates/daemon/tests/serve_channel.rs`: the listing fixture and its expectations
  carry the two members.
- `doc/design.md`: the `channel ls` sentence of the Channel Sessions section gains the two
  members and the two headers; no other line of that file changes.
- `host/crates/hand/src/`: the listing table gains two columns, and `skill.md` describes
  them.
- `host/crates/hand/tests/channel_commands.rs`: the listing cases cover the columns, the
  `N/A` rows and an answer without the members.
- No new dependency, no firmware change, no change to the control-link wire or to IPC
  protocol version `1`, and no persisted state.
