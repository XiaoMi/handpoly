# Proposal

## Why

`hand channel ls` reports what each declared channel is - its locator, alias, transport, state
and throughput - but not where it is. An operator or an agent that must point an external tool
at a channel has to leave `hand` and look the OS serial port up by hand, and on Linux and macOS
that means guessing which `/dev/ttyACM*` or `/dev/ttyUSB*` name belongs to which channel. The
daemon already holds the answer: USB attribution resolved one OS serial port name for every
channel it bound.

## What Changes

- The `channel.list` row (`ChannelEntry`) gains `port: Option<String>` with `#[serde(default)]`
  and no `skip_serializing_if`, placed after `alias` and before `transport`, so a serialized row
  is `dut`, `channel`, `alias`, `port`, `transport`, `state`, `tx_bytes_per_sec`,
  `rx_bytes_per_sec`. `ChannelList` and the `{"channels":[...]}` top-level shape are unchanged.
- The daemon fills `port` from the per-channel binding state it already holds (`slot.port`, the
  port USB attribution resolved from `SerialPortInfo.port_name`): no second enumeration, no port
  open and no board-protocol call is added for listing. The name is passed through verbatim as
  the OS reports it (`COM5`, `/dev/ttyUSB0`, `/dev/ttyACM1`, macOS `/dev/cu.*`); no prefix is
  synthesized from VID/PID or transport and no path is canonicalized.
- A channel with no dedicated OS serial port - a control-stream channel such as `repl:0`, or a
  `serial:4` on a control stream - reports `port: null`. The board's control-link port name is
  never substituted for it.
- `port` is mapping information only. A `capturing` row reports the currently attributed port; a
  `lent` row the port assigned to the lease; an `offline` row the last assigned port the daemon
  retains, and `null` where it has none. It never reports presence, freeness or openability -
  `state` alone does - and it never feeds locator attribution, which still comes only from
  `board.describe` declarations and USB VID/PID/interface/serial matching.
- `hand channel ls` prints a `PORT` column between `ALIAS` and `TRANSPORT`, holding the port name
  verbatim or `-`; `--json` prints the member as a string or `null`. Headers become `DUT`,
  `CHANNEL`, `ALIAS`, `PORT`, `TRANSPORT`, `STATE`, `TX`, `RX`. No new CLI flag, IPC parameter,
  configuration file, firmware change or board-protocol change.
- Wire compatibility: `PROTOCOL_VERSION` stays `1` and `channel.list` is an existing method, so
  `port` is an additive optional response member. A row from an older daemon that omits it
  decodes to `None`, renders `"port": null` in `--json` and `-` in the table, and exits `0`; a
  row from a new daemon still decodes in an older CLI, which ignores the unknown member.
- Invariants kept: `channel ls` reads neither the board's package document nor a local product
  document, emits no `warning` member and no stderr notice, and adds no `endpoint` member or
  object; a `lent` row still adds no lease, holder or token member; locator order and the
  `tx_bytes_per_sec` / `rx_bytes_per_sec` rules are unchanged.
- `host/crates/hand/src/skill.md` and `doc/design.md` are updated only where they state the
  complete set of facts a channel row carries.
- Not in scope: changing locator attribution; stable `/dev/serial/by-id` or persistent USB
  port-path resolution; Windows COM alias mapping; symlink canonicalization; showing VID/PID,
  interface or control stream numbers; an `endpoint` object; lease holder or token details; a
  `--verbose` / `--ports` flag; opening ports from the CLI; a public `channel lend` command; any
  change to daemon ownership or lease behavior; firmware; replacing an installed binary or
  restarting a live daemon.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `channel-management`: `Channel listing` gains the eighth row member `port` and the eighth
  header `PORT`, and its `Lent listing` scenario now says a lent row carries `port` while still
  adding no lease, holder or token member. `The listing exposes no endpoint and no warning`
  keeps both bans and states that a control-stream row reports `port: null` rather than the
  board's control-link port. `Answers without state and recovery paths skip the open-settle
  wait` no longer claims the two rates are the only members `channel.list` gains. One new
  requirement pins the source of `port`, its verbatim OS spelling, the null cases, its behavior
  per state, its mapping-only meaning, the unchanged locator attribution and its optional
  wire form.
- `skill-manual`: `The manual states how a board declares its channels` no longer says
  `transport` is the only fact beyond name, state and throughput rate the host reports; the
  manual also states that the host reports each channel's `port` as its OS serial port name when
  it has one and `null` otherwise.

## Impact

- `host/crates/contracts/src/channel/mod.rs`: `ChannelEntry` gains `port`; its tests
  (`host/crates/contracts/src/channel/tests.rs`) pin the exact row JSON with `port` present, with
  `port` null, and decode a row that omits it or carries an unknown extra member.
- `host/crates/daemon/src/channel/manager/mod.rs`: `ChannelManager::list` fills `port` from the
  slot's assigned port; `host/crates/daemon/src/channel/manager/tests/` gains focused coverage
  for the per-state values; `host/crates/daemon/tests/serve_channel.rs` fixture and expectations
  carry the member.
- `host/crates/hand/src/output/mod.rs`: the table gains the `PORT` column;
  `host/crates/hand/tests/channel_commands.rs` covers the header, the verbatim name, `-` for a
  row without one and an older-daemon row that omits `port`; `host/crates/hand/src/skill.md`
  describes `port` in its two channel-facts places.
- `doc/design.md`: only the `channel ls` field/header sentence and the sentence that says a
  `lent` row adds no port field change.
- No new dependency, no persisted state, no firmware change, no change to the control-link wire
  and no change to IPC protocol version `1`. Behavior is identical on Windows, Linux and macOS:
  the value is `port_name` from the existing `serialport` enumeration, with no `cfg`-gated
  capability difference.
