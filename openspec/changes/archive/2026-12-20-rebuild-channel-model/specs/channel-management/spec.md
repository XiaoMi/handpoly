# Spec Delta

## MODIFIED Requirements

### Requirement: Declared carriers map to the locators they declare

The declarations for a bound board SHALL map each declared channel to the endpoint that
carries it: a `usb` endpoint names an interface of the board's own USB device or of
another USB device by vendor, product and, when that device has more than one
interface, its interface number. Attribution MUST NOT use tty names, COM names, enumeration indexes or USB position to
determine a locator.

#### Scenario: Host enumeration order changes

- **WHEN** the same four CH344 interfaces arrive in a different order and their OS port names have changed
- **THEN** each interface still maps to its specified `serial:N` channel

#### Scenario: The bridge board keeps its mapping

- **WHEN** the `hand_rp2354b` board declares its bridge
- **THEN** bridge interfaces `0`, `2`, `4` and `6` map to `serial:0`, `serial:1`, `serial:2` and `serial:3`

### Requirement: Ambiguous attribution is refused

A new attribution attempt with a `usb` declaration whose device is absent, distinct ports
claiming one declared interface, distinct ports of the bound board claiming its declared
`board`-device interface, missing interface metadata, several devices matching one declaration, a
description the daemon cannot trust, or multiple online HAND `hw_id`s SHALL fail as
`channel-attribution-ambiguous`. The daemon SHALL NOT open an ambiguous port or emit a
partial result; `--device` SHALL NOT bypass attribution.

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
unique attribution and opening succeed. A channel on the board's own USB interface
SHALL become `offline` when the board enumerates no such interface or its port
cannot be opened, without affecting the board's other channels.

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

### Requirement: Canonical channels and aliases

Every bound board SHALL expose exactly the locators declared for it, in locator order. A
request naming an undeclared locator, or an alias the resolved document gives an
undeclared channel, SHALL fail as `channel-not-found` naming the declared locators; any
other name that is not a declared locator or an alias of one SHALL fail as
`channel-not-found`, addressing no channel. The cached manifest MAY give an ordinary
channel command an alias and the settings its transport defines in that channel's entry.

#### Scenario: Unconfigured board

- **WHEN** a board with no valid package is bound
- **THEN** all its declared channels are available with their transport's built-in default settings and buffer capacities

#### Scenario: Alias resolves

- **WHEN** the cached manifest's entry assigns alias `burn` to `serial:0`
- **THEN** ordinary channel commands accepting `burn` operate on `serial:0` and report the canonical name in their results

#### Scenario: Settings without an alias

- **WHEN** a channel entry overrides only `baud_rate` and omits `alias`
- **THEN** the override is valid and the listed channel retains a null alias

#### Scenario: A board with one channel

- **WHEN** a bound board declares only `swd:0`
- **THEN** that channel is available and the board exposes no `serial:N` channel

#### Scenario: Plugin supplies the alias

- **WHEN** the cached manifest declares `com` for `serial:0`
- **THEN** an ordinary channel command accepting `com` resolves it to `serial:0` for that board

#### Scenario: The serial channel takes an alias

- **WHEN** the cached manifest's entry gives `swd:0` the alias `console`
- **THEN** ordinary channel commands accepting `console` resolve to `swd:0` and report the canonical name in their results

#### Scenario: A well-formed locator beyond the board's channels

- **WHEN** a command names `serial:4` on a board that declares `serial:0` through `serial:3` and `swd:0`
- **THEN** the command fails as `channel-not-found` and the failure names the locators declared for it

#### Scenario: A malformed locator is refused

- **WHEN** a command names `serial:00`
- **THEN** the command fails as `channel-not-found` and addresses no channel

#### Scenario: An alias for a channel the board lacks

- **WHEN** the resolved document gives `serial:4` the alias `burn` and a command names `burn`
- **THEN** the command fails as `channel-not-found` and names the locators declared for it

#### Scenario: A foreign locator is refused

- **WHEN** a command names `serial:0` on a board that declares only `swd:0`
- **THEN** the command fails as `channel-not-found` and the failure names `swd:0` as the locator declared for it

#### Scenario: A board declares a word beyond the original two

- **WHEN** a board's description declares `i2c:0` and `serial:4`, and a command names `i2c:0`
- **THEN** the command addresses that channel by the locator exactly as declared, and the word `i2c` decides nothing beyond naming it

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

### Requirement: DUT serial interface mapping

A channel whose endpoint is `usb` on the `board` device SHALL map to the OS port of the
board's own USB device that reports the declared interface, when that interface enumerates
as a serial port. The board's other USB interfaces SHALL not be candidates. Attribution
MUST NOT use tty names, COM names, or enumeration indexes to determine the locator, and
SHALL NOT branch on the locator's word: `swd:0` binds this way because of its endpoint,
not because of its name.

#### Scenario: Interface 6 is the channel

- **WHEN** the bound board's description declares `swd:0` on its own interface `6` and the board's USB device reports interface `6` as a serial port
- **THEN** that port is `swd:0` for that `hw_id`

#### Scenario: Another device's interface 6 is not the channel

- **WHEN** a serial port of another vendor or product, or with another serial, reports interface `6`
- **THEN** it is not `swd:0` of the bound board and no channel is bound to it

### Requirement: DUT serial channel settings

A channel SHALL take the serial settings, the alias and the ring capacity of any other channel from the product document. A document whose entry declares a member its channel's transport does not define, or a flow control other than `none` for a UART the firmware drives, SHALL fail validation as `config-invalid` naming the document and the member. A UART the firmware drives is one whose endpoint is `usb` on the `board` device: it is an instance of the firmware's `uart` peripheral, which has no handshake lines.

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

### Requirement: DUT serial channel is blind to the line function

A channel SHALL report `capturing` whenever its endpoint is open, whatever its lines carry at the moment. The daemon SHALL NOT infer or report a line function, so the SWD and serial functions of `swd:0`'s debug lines are invisible to it. `send` SHALL report the bytes the endpoint accepted, and `read` and `attach` SHALL deliver whatever the endpoint yields.

#### Scenario: Lines carry SWD

- **WHEN** the bound board's debug lines carry the SWD function and `swd:0` is open
- **THEN** `swd:0` reports `capturing`, `hand channel send swd:0 "AT"` reports `sent` as `3`, and `read` returns nothing

#### Scenario: Lines carry the serial function

- **WHEN** the bound board's debug lines carry the serial function and a DUT sends `ok` at the configured line coding
- **THEN** `read` and `attach` on `swd:0` deliver those bytes

#### Scenario: A bit rate beyond the board's UART

- **WHEN** `swd:0` is configured with a bit rate above what the board's UART can produce
- **THEN** the channel opens, the board runs at its highest rate, and the host is told nothing

### Requirement: The channels declared for a board decide which channels it has

The daemon SHALL bind only the channels declared for the bound board and SHALL NOT bind a
channel that is not declared for it, whatever devices are enumerated. A board for which no
`attached`-device channel is declared SHALL ignore every other serial device on the host.
A declared channel whose device or interface is absent SHALL be listed and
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
SHALL be printable ASCII. A declared transport SHALL be one this daemon implements.
The board identifier SHALL be non-empty printable text.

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
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that channel and transport, and no port is opened

### Requirement: The product document may overlay carriers

The daemon SHALL merge the `carriers` member of the bound board's cached manifest over
the board's description, and SHALL recompute the result for every binding attempt. The
channels declared for a board SHALL then be its description overlaid by that member. An
entry for a channel the board does not declare SHALL add that channel as a declaration
with a `usb` endpoint on an `attached` device, carrying a vendor id, a product id and
an interface number. A board that publishes no valid package SHALL have no overlay.

#### Scenario: An overlay adds a carrier

- **WHEN** a board's description declares no `attached`-device channel and its cached manifest declares one for `serial:0`
- **THEN** `serial:0` is bound to the declared device when exactly one enumerated port carries it

#### Scenario: A board without a package has no overlay

- **WHEN** a board publishes no package, or a package that failed validation
- **THEN** the channels declared for it are its description's

### Requirement: An overlay cannot change the baseline

An overlay entry for a channel the board's description already declares SHALL add only a
serial number. An entry SHALL NOT change the vendor id, product id or interface number of
a declaration the board makes, SHALL NOT remove a declaration and SHALL NOT declare a
channel the board carries on its own USB device. An entry that breaks one of these
rules SHALL fail as `config-invalid` naming the document.

#### Scenario: An overlay adds a serial number

- **WHEN** a board's description declares `serial:0` on a bridge interface without a serial and its cached manifest declares a serial for `serial:0`
- **THEN** the device whose reported serial equals the declared serial after ASCII upper-casing is the one that binds

#### Scenario: An overlay cannot re-point a baseline channel

- **WHEN** the cached manifest declares a vendor id, product id or interface number for `serial:0` that differs from the description's
- **THEN** the command fails as `config-invalid` naming the document

#### Scenario: An overlay cannot declare the board's own interface

- **WHEN** the cached manifest's carriers declare, as a `kind: usb` entry, a channel the board's description declares on its own device
- **THEN** the command fails as `config-invalid` naming the document

## ADDED Requirements

### Requirement: Channel settings are judged by the channel's transport

A product document's entry SHALL declare only the members its channel's transport
defines. At bind time, against the transport the board's description names for the
channel, an entry declaring a member the transport does not define SHALL fail as
`config-invalid` naming the document, the channel and the member. The `uart` transport
defines `baud_rate`, `data_bits`, `parity`, `stop_bits`,
`flow_control`, `line_ending` and `buffer_bytes`.

#### Scenario: The transport is the board's word

- **WHEN** a document's entry for `serial:4` declares a member that the transport the board's description names for `serial:4` does not define
- **THEN** the bind fails as `config-invalid` naming the document, the channel and the member, and the board's other channels bind

#### Scenario: A member a newer transport defines is ignored

- **WHEN** a document's entry declares a member no transport this host implements defines, such as `rts`
- **THEN** the document validates and the member has no effect

### Requirement: Setup rejects a package the board cannot carry

Setup SHALL judge each entry of the document it is given against the live declarations of
the device it names. An entry for a declared channel whose member the live transport does
not define SHALL fail the setup as `config-invalid` naming the file, the channel and the
member, before anything is published; the device keeps its previously published package.

#### Scenario: Setup refuses a package the board cannot carry

- **WHEN** `hand device setup --from` names a document whose `swd:0` entry declares `flow_control` `hardware` while the device's live declarations carry `swd:0` on the `board` device
- **THEN** the setup fails as `config-invalid` naming the file, the channel and the member, nothing is published, and the device keeps its previously published package
