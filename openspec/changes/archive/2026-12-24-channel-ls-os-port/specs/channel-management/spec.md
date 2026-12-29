# Spec Delta

## MODIFIED Requirements

### Requirement: Channel listing

When a board is bound, `hand channel ls [--device <DEVICE>] [--json]` SHALL report one row
per channel declared for the bound board, in locator order, with `dut`, `channel`, `alias`,
`port`, `transport`, `state`, `tx_bytes_per_sec` and `rx_bytes_per_sec`. The table headers
SHALL be `DUT`, `CHANNEL`, `ALIAS`, `PORT`, `TRANSPORT`, `STATE`, `TX`, and `RX`.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object whose sole member is a `channels` array, aliases use `null` when
  absent, each row's `port` is its OS serial port name or `null`, each row's `transport` is its declared transport, each row carries `tx_bytes_per_sec`
  and `rx_bytes_per_sec`, and rows run in locator order over the board's declared channels

#### Scenario: Text listing

- **WHEN** `hand channel ls` succeeds without `--json`
- **THEN** the table's headers are `DUT`, `CHANNEL`, `ALIAS`, `PORT`, `TRANSPORT`, `STATE`, `TX` and `RX`, a row's `PORT` cell prints its OS serial port name verbatim, and a row without one prints `-`

#### Scenario: Lent listing

- **WHEN** a channel is lent and no discovery or attribution failure blocks listing
- **THEN** its existing `state` field is `lent`, it reports no throughput, its `port` is the OS serial port name assigned to the lease, and no lease, holder or token field is added

#### Scenario: Nothing has been bound

- **WHEN** no HAND board is online and no earlier binding exists
- **THEN** the list is empty, human output says no channels were found, JSON is `{"channels":[]}`, and the command exits `0`

#### Scenario: A board with fewer channels

- **WHEN** the bound board declares only `swd:0`
- **THEN** the listing carries one row for `swd:0` and no row for any `serial:N` channel

### Requirement: The listing exposes no endpoint and no warning

No endpoint member SHALL appear. No `warning` member SHALL be emitted, because the command
reads no document. A row's `port` SHALL be only the OS serial port name the daemon holds for
that channel, never an `endpoint` declaration object, and SHALL be `null` for a channel with
no dedicated OS serial port.

#### Scenario: A control-endpoint row

- **WHEN** the bound board declares `serial:4` on a control stream and `hand channel ls` runs
- **THEN** the row for `serial:4` shows its transport and state like every other row, its `port` is `null` (`-` in the table) rather than the board's control port name, and no `endpoint` member or object says which endpoint carries it

#### Scenario: No warning when the configuration is valid

- **WHEN** the board's resolution succeeds
- **THEN** the object has no `warning` member, not even `null`, and stderr carries no notice

#### Scenario: Configuration warning in text mode

- **WHEN** the bound board's resolution fails and `hand channel ls` runs without `--json`
- **THEN** stderr carries no warning and stdout carries only the table, because the list reads no document

#### Scenario: Configuration warning in JSON mode

- **WHEN** the bound board's resolution fails and `hand channel ls --json` runs
- **THEN** the object has no `warning` member and `channels` lists the board's declared channels

### Requirement: Answers without state and recovery paths skip the open-settle wait

Commands whose answer carries no channel state - `channel.read`, `channel.attach`,
`channel.lend` - a release's recovery reconciliation, and the background poll SHALL NOT
perform the open-settle wait; a lend SHALL still await the close acknowledgements its
acquisition requires. A reconciliation that dispatches no open and finds none in flight
SHALL add no wait. The states and error kinds SHALL remain unchanged; `channel.list` gains
only the members `Channel listing` names.

#### Scenario: Steady state pays nothing

- **WHEN** a reconciliation dispatches no open and none is in flight
- **THEN** it adds no wait and opens nothing

#### Scenario: An answer without state skips the open-settle wait

- **WHEN** `channel.read`, `channel.attach` or `channel.lend` reconciles while an open attempt is in flight
- **THEN** it performs no open-settle wait, a lease conflict still reports `channel-lent` at once, and a lend still awaits its close acknowledgements

#### Scenario: Release recovery does not wait

- **WHEN** `channel.release` ends a lease and triggers its recovery reconciliation
- **THEN** the release answers without waiting for the recovery opens

#### Scenario: No state is added

- **WHEN** any command waits, or its wait expires
- **THEN** rows still carry only `capturing`, `offline` or `lent`, no public method or error kind is added, and the only members `channel.list` gains are `tx_bytes_per_sec`, `rx_bytes_per_sec` and `Channel listing`'s `port`

## ADDED Requirements

### Requirement: A row's OS serial port

Each `channel.list` row SHALL carry `port`: the OS serial port name the daemon's binding
assigned to that channel, verbatim as the OS spells it. A channel with no dedicated OS serial
port SHALL carry `null`. `port` SHALL express the logical-to-OS-port mapping only, never
presence, freeness or openability, and SHALL NOT take part in locator attribution.

#### Scenario: A USB-carried channel reports its OS port

- **WHEN** a bound board declares `serial:0` on a bridge interface and `swd:0` on the board's own USB interface and both are attributed
- **THEN** each of those rows carries `port` equal to the OS port name attributed to it, verbatim - `COM5`, `/dev/ttyUSB0`, `/dev/ttyACM1` or a macOS `/dev/cu.*` name as the OS reported it - with no prefix synthesized from a VID/PID or a transport and no canonicalized or symlink-resolved path

#### Scenario: The listing reads only the binding

- **WHEN** `hand channel ls` runs
- **THEN** `port` comes from the daemon's own per-channel binding state, with no second USB enumeration, no port opened and no board-protocol call made for it

#### Scenario: A channel with no dedicated OS serial port

- **WHEN** the bound board declares `repl:0`, or `serial:4` on a control stream, and `hand channel ls` runs
- **THEN** that row's `port` is `null` in every state and the table prints `-`, and the board's control-link port name is never reported for it

#### Scenario: A capturing row

- **WHEN** a USB-carried channel is `capturing`
- **THEN** its `port` is the OS serial port name currently attributed to it

#### Scenario: A lent row

- **WHEN** a USB-backed channel is `lent`
- **THEN** its `port` is the OS serial port name assigned to the lease, the same name `channel.lend` returned, and it stays that name for the whole lease even if enumeration reports another name or none

#### Scenario: An offline row with an assigned port

- **WHEN** a channel is `offline` because its port cannot be opened, or because its board is temporarily absent while the daemon retains the binding
- **THEN** its `port` is the last OS serial port name the daemon assigned to it

#### Scenario: An offline row without an assigned port

- **WHEN** a channel is `offline` because the interface or declared device that carried it is missing while the board is online, so the daemon holds no port for it
- **THEN** its `port` is `null`

#### Scenario: A port is not a promise

- **WHEN** a row carries a `port`
- **THEN** nothing in the listing says that port is present, free or openable by an external tool, and `state` alone expresses availability

#### Scenario: A port never decides a locator

- **WHEN** the daemon attributes channels
- **THEN** locators still come only from the board's `board.describe` declarations and USB VID/PID/interface/serial matching, and a `port` name is never used to look a channel up

#### Scenario: A row without the member

- **WHEN** `channel.list` answers a row that carries no `port` member
- **THEN** `hand channel ls` prints `-` in the `PORT` column, `--json` prints `"port": null`, and the command exits `0`

#### Scenario: A row that carries the member

- **WHEN** `channel.list` answers a row that carries `port`
- **THEN** the CLI renders that value unchanged in both modes

#### Scenario: An unknown member is ignored

- **WHEN** a `channel.list` row is decoded by a build that does not know `port`, or by this build a row that carries a member it does not know
- **THEN** the row decodes and the unknown member is ignored, and `PROTOCOL_VERSION` stays `1`
