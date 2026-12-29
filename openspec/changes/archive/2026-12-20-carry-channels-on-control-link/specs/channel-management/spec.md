# Spec Delta

## MODIFIED Requirements

### Requirement: Single-board channel attribution

The daemon SHALL bind channels only for exactly one distinct online HAND `hw_id`, after
repeated control-interface reports collapse, and only for that board's declared channels.
The MCU `hw_id` SHALL identify the board. A declaration's serial number SHALL select the
device it names; no other serial number SHALL decide a locator. A valid cached manifest's
`model` SHALL supply the displayed `dut`, otherwise `hw_id` SHALL. The board's own serial
interface SHALL take no part in the binding.

#### Scenario: One board and one complete bridge

- **WHEN** one online HAND control interface reports `hw_id` `05B8FFD649769855` and the board's description declares a CH344 bridge whose interfaces `0`, `2`, `4`, and `6` are present exactly once
- **THEN** the daemon binds four channels to that `hw_id`, regardless of the CH344 serial value

#### Scenario: Configured board alias

- **WHEN** the uniquely bound board's valid cached package declares `model` `front-lock`
- **THEN** its channels carry `dut` `front-lock` while retaining the same `hw_id`, without consulting a host binding

#### Scenario: Board without the serial interface

- **WHEN** one online HAND control interface reports `hw_id` `05B8FFD649769855`, the board's description declares that bridge and `swd:0` on interface `6`, and the board's USB device enumerates no interface `6`
- **THEN** the daemon binds the four bridge channels to that `hw_id` and `swd:0` is `offline`

#### Scenario: A board that declares one channel

- **WHEN** one online HAND control interface reports `hw_id` `05B8FFD649769855` and the board's description declares only `swd:0`
- **THEN** the daemon binds that one channel and reports no other channel for the board

#### Scenario: A board declares a control-endpoint channel

- **WHEN** one online HAND control interface reports `hw_id` `05B8FFD649769855` and the board's description declares `serial:4` on control stream `0`
- **THEN** the daemon binds `serial:4` to stream `0` of that board's control session, beside every USB-endpoint channel the board declares

### Requirement: Declared carriers map to the locators they declare

The declarations for a bound board SHALL map each declared channel to the endpoint that
carries it: a `usb` endpoint names an interface of the board's own USB device or of another
USB device by vendor, product and, when that device has more than one interface, its
interface number; a `control` endpoint names a stream of the board's control link.
Attribution MUST NOT use tty names, COM names, enumeration indexes or USB position to
determine a locator.

#### Scenario: Host enumeration order changes

- **WHEN** the same four CH344 interfaces arrive in a different order and their OS port names have changed
- **THEN** each interface still maps to its specified `serial:N` channel

#### Scenario: The bridge board keeps its mapping

- **WHEN** the `hand_rp2354b` board declares its bridge
- **THEN** bridge interfaces `0`, `2`, `4` and `6` map to `serial:0`, `serial:1`, `serial:2` and `serial:3`

#### Scenario: A control stream needs no port

- **WHEN** the bound board declares `serial:4` on control stream `0`
- **THEN** `serial:4` is bound without any OS port, and no port of the board other than the control port is opened for it

### Requirement: Ambiguous attribution is refused

A new attribution attempt with a `usb` declaration whose device is absent, distinct ports
claiming one declared interface, distinct ports of the bound board claiming its declared
`board`-device interface, missing interface metadata, several devices matching one declaration, a
description the daemon cannot trust, or multiple online HAND `hw_id`s SHALL fail as
`channel-attribution-ambiguous`. The daemon SHALL NOT open an ambiguous port or emit a
partial result; `--device` SHALL NOT bypass attribution. Two declared channels naming one
control stream SHALL fail the same way.

#### Scenario: Incomplete bridge

- **WHEN** one HAND board is online but only CH344 interfaces `0`, `2`, and `4` are present
- **THEN** the channel command fails as `channel-attribution-ambiguous` and no listed port is opened

#### Scenario: Duplicate interface

- **WHEN** two distinct enumerated CH344 ports both claim interface `0`
- **THEN** attribution fails as `channel-attribution-ambiguous` rather than selecting either port

#### Scenario: Identical port report repeats

- **WHEN** the host reports the same OS port and interface more than once but otherwise provides one complete set
- **THEN** repeated reports collapse before attribution and do not create ambiguity

#### Scenario: Multiple boards

- **WHEN** two distinct online HAND `hw_id`s are present, even if their CH344 bridges are complete
- **THEN** channel attribution fails as `channel-attribution-ambiguous`, and `--device` does not bypass the failure

#### Scenario: Duplicate serial interface

- **WHEN** two distinct ports of the bound board both report interface `6`
- **THEN** attribution fails as `channel-attribution-ambiguous` rather than selecting either port

#### Scenario: Two channels name one stream

- **WHEN** a board's description declares `serial:4` and `i2c:0` both on control stream `1`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming the stream, and no stream is opened

#### Scenario: Several devices match one declaration

- **WHEN** one declaration names a vendor and product that two enumerated devices share
- **THEN** attribution fails as `channel-attribution-ambiguous` and names the remedy in its detail

#### Scenario: A device with several ports is not named by interface

- **WHEN** a `usb` declaration names a vendor and product whose only enumerated device reports more than one port, and the declaration names no interface
- **THEN** attribution fails as `channel-attribution-ambiguous` rather than selecting one of the ports

### Requirement: Offline detection and automatic recovery

A previously bound channel that is neither reserved nor lent SHALL become `offline` when
its board or its declared device disappears, or its port cannot be opened. The daemon
SHALL close a failed handle, retain history, retry automatically, and resume capture after
unique attribution and opening succeed. A channel on the board's own USB interface SHALL
become `offline` when the board enumerates no such interface or its port cannot be opened;
a channel on a control stream SHALL become `offline` when its board's control session is
down or `stream.open` is refused, and SHALL reopen when the session returns. Neither
affects the board's other channels.

#### Scenario: Board is unplugged

- **WHEN** a bound board whose channels are neither reserved nor lent stops enumerating
- **THEN** its channels become `offline`, their buffers remain available, and replacement hardware is not selected as the same board

#### Scenario: Established bridge loses an interface

- **WHEN** an already bound board with no reserved or lent channels remains present but its CH344 set becomes incomplete
- **THEN** its channels become `offline`, their buffers are retained, and reconciliation retries until the complete unambiguous set returns

#### Scenario: Port is occupied

- **WHEN** attribution succeeds but another process prevents the daemon from opening `serial:1`
- **THEN** `serial:1` becomes `offline` without changing the other channels' identities, and the daemon retries the open

#### Scenario: Bridge returns

- **WHEN** the same bound board and a complete unambiguous CH344 set return after an offline interval
- **THEN** capture resumes into the retained rings without requiring a daemon restart

#### Scenario: Lent channel is not offlined

- **WHEN** a lent board or bridge stops enumerating
- **THEN** the channel remains `lent`, its ring is retained, and reconciliation does not try to open its port

#### Scenario: Firmware without the serial interface

- **WHEN** a bound board enumerates its CH344 bridge completely but no interface `6`
- **THEN** `swd:0` is `offline`, the four CH344 channels keep their own states, and reconciliation keeps retrying `swd:0`

#### Scenario: A declared device disappears

- **WHEN** a bound board whose declared external device stops enumerating while the board itself remains
- **THEN** the channels that device carried become `offline`, the board's own channels keep their states, and reconciliation retries

#### Scenario: The control session drops

- **WHEN** a bound board's control session fails and is dropped
- **THEN** its control-stream channels become `offline` with their rings retained, its USB-endpoint channels keep capturing, and the streams reopen when a new session is established

#### Scenario: A stream the board refuses

- **WHEN** the daemon opens a declared control stream and the board answers `invalid-params`
- **THEN** that channel becomes `offline` with a reason naming the board's answer, and the board's other channels keep their states

### Requirement: Channel listing

When a board is bound, `hand channel ls [--device <DEVICE>] [--json]` SHALL report one row
per channel declared for the bound board, in locator order, with `dut`, `channel`, `alias`,
`transport`, and `state`. The table headers SHALL be `DUT`, `CHANNEL`, `ALIAS`, `TRANSPORT`,
and `STATE`. `dut` SHALL be the package's `model` when the board publishes a valid package,
else its `hw_id`. `transport` SHALL be the declared transport's name. No endpoint member
SHALL appear. No `warning` member SHALL be emitted, because the command reads no
document.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object whose sole member is a `channels` array, aliases use `null` when
  absent, each row's `transport` is its declared transport, and rows run in locator order over the board's declared channels

#### Scenario: A control-endpoint row

- **WHEN** the bound board declares `serial:4` on a control stream and `hand channel ls` runs
- **THEN** the row for `serial:4` shows its transport and state like every other row, and nothing in the table says which endpoint carries it

#### Scenario: No warning when the configuration is valid

- **WHEN** the board's resolution succeeds
- **THEN** the object has no `warning` member, not even `null`, and stderr carries no notice

#### Scenario: Lent listing

- **WHEN** a channel is lent and no discovery or attribution failure blocks listing
- **THEN** its existing `state` field is `lent` and no lease, holder, token, or port field is added

#### Scenario: Nothing has been bound

- **WHEN** no HAND board is online and no earlier binding exists
- **THEN** the list is empty, human output says no channels were found, JSON is `{"channels":[]}`, and the command exits `0`

#### Scenario: A board with fewer channels

- **WHEN** the bound board declares only `swd:0`
- **THEN** the listing carries one row for `swd:0` and no row for any `serial:N` channel

#### Scenario: Configuration warning in text mode

- **WHEN** the bound board's resolution fails and `hand channel ls` runs without `--json`
- **THEN** stderr carries no warning and stdout carries only the table, because the list reads no document

#### Scenario: Configuration warning in JSON mode

- **WHEN** the bound board's resolution fails and `hand channel ls --json` runs
- **THEN** the object has no `warning` member and `channels` lists the board's declared channels

#### Scenario: Plugin degradation warning in JSON mode

- **WHEN** the board's package is `Invalid` and `hand channel ls --json` runs
- **THEN** the object has no `warning` member and the rows carry `dut` equal to the board's `hw_id`

#### Scenario: Plugin degradation warning in text mode

- **WHEN** the board's package is `Invalid` and `hand channel ls` runs without `--json`
- **THEN** one table goes to stdout with `hw_id` in the `DUT` column and stderr carries no notice

### Requirement: DUT serial channel settings

A channel SHALL take the serial settings, the alias and the ring capacity of any other channel from the product document. A document whose entry declares a member its channel's transport does not define, or a flow control other than `none` for a UART the firmware drives, SHALL fail validation as `config-invalid` naming the document and the member. A UART the firmware drives is one whose endpoint is `control`, or `usb` on the `board` device: it is an instance of the firmware's `uart` peripheral, which has no handshake lines.

#### Scenario: Flow control is refused in a product document

- **WHEN** a product document's entry for `swd:0` declares `flow_control` `software` or `hardware`
- **THEN** the document fails validation as `config-invalid` naming the document and flow control

#### Scenario: Flow control is accepted on a bridge UART

- **WHEN** a product document's entry for `serial:0`, whose endpoint is `usb` on the `attached` CH344 device, declares `flow_control` `hardware`
- **THEN** the document validates and the setting is applied through the OS port, as before this change

#### Scenario: Invalid cached package falls back to built-in defaults

- **WHEN** the cached manifest's `swd:0` entry declares `flow_control` `software`
- **THEN** the package fails validation, the board binds with the built-in defaults, and a document-dependent command fails as `config-invalid` naming the package path

#### Scenario: Product default applies

- **WHEN** the cached manifest declares 921600 baud for `swd:0`
- **THEN** `swd:0` opens at bind time at 921600 with its other fields at their built-in defaults

#### Scenario: Other settings apply unchanged

- **WHEN** the resolved document's `swd:0` entry declares 7 data bits, even parity and 2 stop bits
- **THEN** `swd:0` opens with those values

### Requirement: The channels declared for a board decide which channels it has

The daemon SHALL bind only the channels declared for the bound board and SHALL NOT bind a
channel that is not declared for it, whatever devices are enumerated. A board for which no
`attached`-device channel is declared SHALL ignore every other serial device on the host.
A declared channel whose device, interface or stream is absent SHALL be listed and
`offline`; a channel that is not declared for the board SHALL NOT be listed.

#### Scenario: A stray bridge is not bound

- **WHEN** a board declares only `swd:0` and a CH344 device is enumerated on the same host
- **THEN** no channel of that board is bound to the CH344 device and no `serial:N` channel is listed

#### Scenario: A declared device is bound

- **WHEN** a board declares an `attached`-device channel by vendor, product and interface and exactly one enumerated port carries it
- **THEN** that channel is bound to that port

#### Scenario: A declared self interface is absent

- **WHEN** a board declares `swd:0` on an interface its own USB device does not enumerate as a serial port
- **THEN** `swd:0` is listed as `offline` and the board's other declared channels keep their own states

#### Scenario: A well-formed locator the board does not declare

- **WHEN** a board declares `serial:0` through `serial:3` and `swd:0`, and no `serial:4` is declared for it
- **THEN** no channel is bound to `serial:4` and no `serial:4` row is listed, whatever devices are enumerated

### Requirement: A description's declarations are validated

A locator SHALL be spelled as `control-link` defines and SHALL appear once. A `board`-device
endpoint's interface SHALL NOT be the board's control or REPL interface. An `attached`
endpoint's vendor and product id SHALL be non-zero and SHALL NOT be the board's own. An
`attached` endpoint for a device with more than one port SHALL name an interface. A serial
SHALL be printable ASCII. A declared transport SHALL be one this daemon implements. Two
declarations SHALL NOT name one control stream. The board identifier SHALL be non-empty
printable text.

#### Scenario: A malformed locator

- **WHEN** a board's description declares the channel `serial:00`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator, and no port is opened

#### Scenario: A self declaration names the control interface

- **WHEN** a board's description declares a `board`-device channel on the interface that carries its control link
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that declaration

#### Scenario: A carrier impersonates the board

- **WHEN** a board's description declares an `attached` channel whose vendor and product id are the board's own
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that declaration

#### Scenario: A locator of an unknown kind

- **WHEN** a board's description declares the channel `Serial:0`, a word outside the locator spelling
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator, and no port is opened

#### Scenario: A locator with an empty word

- **WHEN** a board's description declares the channel `:0`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator, and no port is opened

#### Scenario: A duplicated locator

- **WHEN** a board's description declares `serial:0` twice
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator

#### Scenario: A transport the daemon does not implement

- **WHEN** a board's description declares the transport `i2c`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that channel and transport, and no port or stream is opened

## ADDED Requirements

### Requirement: A control-endpoint channel captures like any other

A channel on a control stream SHALL open its stream at bind time with the settings its
entry declares, SHALL append the bytes of every `stream.data` frame to its ring in arrival
order, and SHALL write the bytes of `channel.send` and attachment input through
`stream.write`. `read`, `attach`, `send`, the alias, the ring capacity and the
`capturing`/`offline`/`lent` states SHALL apply to it unchanged.

#### Scenario: Bytes flow from the board

- **WHEN** the board emits a `stream.data` frame of `abc` on an open stream
- **THEN** the channel's ring gains those three bytes and `hand channel read` on the channel returns them

#### Scenario: Bytes flow to the board

- **WHEN** `hand channel send serial:4 "AT"` runs on a control-stream channel with line ending LF
- **THEN** the daemon sends one `stream.write` of `41 54 0a`, and reports `sent` as the number the board accepted

#### Scenario: A refused write is reported

- **WHEN** the board answers a `stream.write` with `accepted` `1` for three bytes
- **THEN** `send` reports `sent` as `1`, and the two unaccepted bytes are not queued

#### Scenario: An attachment sees the stream

- **WHEN** a client attaches to a control-stream channel and the board emits a frame
- **THEN** the attachment receives those bytes as a `channel.data` notification exactly as for a USB-endpoint channel

#### Scenario: A record stream stays whole

- **WHEN** a record stream's channel receives a `stream.record` frame and a client sends one record through `send`
- **THEN** the ring gains the record as one unit, and the daemon delivers the send as one `stream.write`

### Requirement: A control-endpoint channel cannot be lent

`channel.lend` SHALL refuse a group naming a control-endpoint channel as `config-invalid`
naming the channel and saying it has no port to hand to an external tool, and SHALL lend
no member of the group. A `download` target whose channel is a control-endpoint channel
SHALL fail the lend the same way before any hook or programmer runs.

#### Scenario: A direct group names a stream channel

- **WHEN** `channel.lend` names `serial:4`, carried by a control stream, beside `serial:0`
- **THEN** the whole request fails as `config-invalid` naming `serial:4`, and `serial:0` is not lent

#### Scenario: A download target names a stream channel

- **WHEN** the selected download target's channel resolves to `serial:4`, carried by a control stream
- **THEN** the lend fails as `config-invalid` naming `serial:4` before any hook or programmer, and no port is rendered
