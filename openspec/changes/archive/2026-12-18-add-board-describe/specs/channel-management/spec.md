# Spec Delta

## RENAMED Requirements

- FROM: `### Requirement: Explicit CH344 interface mapping`
- TO: `### Requirement: Declared carriers map to the locators they declare`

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

### Requirement: Declared carriers map to the locators they declare

The declarations for a bound board SHALL map each declared channel to the interface or
device that carries it: a `self` declaration names an interface of the board's own USB
device, and a `usb` declaration names the vendor, the product and, when that device has more
than one interface, the interface number of another USB device. Attribution MUST NOT use tty
names, COM names, enumeration indexes or USB position to determine a locator.

#### Scenario: Host enumeration order changes

- **WHEN** the same four CH344 interfaces arrive in a different order and their OS port names have changed
- **THEN** each interface still maps to its specified `serial:N` channel

#### Scenario: The bridge board keeps its mapping

- **WHEN** the `hand_rp2354b` board declares its bridge
- **THEN** bridge interfaces `0`, `2`, `4` and `6` map to `serial:0`, `serial:1`, `serial:2` and `serial:3`

### Requirement: Ambiguous attribution is refused

A new attribution attempt with a `usb` declaration whose device is absent, distinct ports
claiming one declared interface, distinct ports of the bound board claiming its declared
`self` interface, missing interface metadata, several devices matching one declaration, a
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
unique attribution and opening succeed. A `self` channel SHALL become `offline` when the
board enumerates no such interface or its port cannot be opened, without affecting the
board's other channels.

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
channel command an alias and serial settings in that channel's entry.

#### Scenario: Unconfigured board

- **WHEN** a board with no valid package is bound
- **THEN** its declared channels are available with default serial settings and buffer capacities

#### Scenario: A board with one channel

- **WHEN** a bound board declares only `swd:0`
- **THEN** that channel is available and the board exposes no `serial:N` channel

#### Scenario: Alias resolves

- **WHEN** the cached manifest's entry assigns alias `burn` to `serial:0`
- **THEN** ordinary channel commands accepting `burn` operate on `serial:0` and report the canonical name in their results

#### Scenario: Settings without an alias

- **WHEN** a channel entry overrides only `baud_rate` and omits `alias`
- **THEN** the override is valid and the listed channel retains a null alias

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

### Requirement: Channel listing

When a board is bound, `hand channel ls [--device <DEVICE>] [--json]` SHALL report one row
per channel declared for the bound board, in locator order, with `dut`, `channel`, `alias`,
`transport`, and `state`. The table headers SHALL be `DUT`, `CHANNEL`, `ALIAS`, `TRANSPORT`,
and `STATE`. `dut` SHALL be the package's `model` when the board publishes a valid package,
else its `hw_id`. No `warning` member SHALL be emitted, because the command reads no
document.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object whose sole member is a `channels` array, aliases use `null` when
  absent, transport is `serial`, and rows run in locator order over the board's declared channels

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

### Requirement: DUT serial interface mapping

The canonical channel `swd:0` SHALL map to the USB interface the board's baseline declares
for it, that is an interface of the board's own USB device, when that interface enumerates
as a serial port. Attribution MUST NOT use tty names, COM names, or enumeration indexes to
determine the locator.

#### Scenario: Interface 6 is the channel

- **WHEN** the bound board's baseline declares interface `6` for `swd:0` and the board's USB device reports interface `6` as a serial port
- **THEN** that port is `swd:0` for that `hw_id`

#### Scenario: Another device's interface 6 is not the channel

- **WHEN** a serial port of another vendor or product, or with another serial, reports interface `6`
- **THEN** it is not `swd:0` of the bound board and no channel is bound to it

### Requirement: Conflicting snapshots after binding

After binding, conflicts SHALL close handles and apply `offline` only to channels that are
neither reserved nor lent, while retaining the binding and rings. Ordinary operations and
new lends SHALL report ambiguity; release SHALL remain available. Reserved/lent channels
SHALL retain their acquisition/lent state without reopening.

#### Scenario: Conflict appears

- **WHEN** a second distinct HAND `hw_id` appears after channels were capturing without leases
- **THEN** their handles close and their logical state becomes `offline`, while ordinary channel operations report attribution ambiguity

#### Scenario: Conflict clears

- **WHEN** the conflicting snapshot clears and the originally bound `hw_id` and its complete unambiguous declared set are unique again
- **THEN** capture resumes without discarding the pre-conflict capture history

#### Scenario: Conflict during a lease

- **WHEN** an attribution conflict appears while one channel is lent
- **THEN** that channel remains lent with its ring intact, no handle is opened for it, and its owner can still release the lease

### Requirement: First-version state boundaries

Channels SHALL report `capturing`, `offline`, or `lent`; a successful lease is the only source of `lent`. Mux-aware offline detection remains unsupported. Daemon and CLI SHALL use the same version, protocol version SHALL remain `1`, and no unknown-state translation SHALL be added.

#### Scenario: UART mux switches away

- **WHEN** a mux switches a UART away while the port of the carrier that declares it remains enumerated and openable
- **THEN** this version does not report a mux-derived `offline` transition

#### Scenario: No download integration

- **WHEN** no channel lease has been committed
- **THEN** no channel command invents a `lent` transition or exclusive-tool handoff

#### Scenario: Mixed-version deployment

- **WHEN** a daemon and CLI are deployed together
- **THEN** they use the same version and protocol `1`, without claiming that an older CLI can decode `lent`

## ADDED Requirements

### Requirement: The channels declared for a board decide which channels it has

The daemon SHALL bind only the channels declared for the bound board and SHALL NOT bind a
channel that is not declared for it, whatever devices are enumerated. A board for which no
`usb` channel is declared SHALL ignore every other serial device on the host. A declared
channel whose device or interface is absent SHALL be listed and `offline`; a channel that is
not declared for the board SHALL NOT be listed.

#### Scenario: A stray bridge is not bound

- **WHEN** a board declares only `swd:0` and a CH344 device is enumerated on the same host
- **THEN** no channel of that board is bound to the CH344 device and no `serial:N` channel is listed

#### Scenario: A declared device is bound

- **WHEN** a board declares a `usb` channel by vendor, product and interface and exactly one enumerated port carries it
- **THEN** that channel is bound to that port

#### Scenario: A declared self interface is absent

- **WHEN** a board declares `swd:0` on an interface its own USB device does not enumerate as a serial port
- **THEN** `swd:0` is listed as `offline` and the board's other declared channels keep their own states

#### Scenario: A well-formed locator the board does not declare

- **WHEN** a board declares `serial:0` through `serial:3` and `swd:0`, and no `serial:4` is declared for it
- **THEN** no channel is bound to `serial:4` and no `serial:4` row is listed, whatever devices are enumerated

### Requirement: A description the daemon cannot trust is refused

The daemon SHALL validate a board's description before it decides any port. A description
that breaks a rule SHALL fail the attribution as `channel-attribution-ambiguous`, naming
the offending declaration, and the daemon SHALL open no port for that board.

#### Scenario: A description is validated before a port is chosen

- **WHEN** a board answers a description request
- **THEN** the daemon validates every declaration before it selects any port

### Requirement: A description's declarations are validated

A locator SHALL be spelled as `control-link` defines and SHALL appear once. A `self` interface SHALL
NOT be the board's control or REPL interface. A `usb` declaration's vendor and product id
SHALL be non-zero and SHALL NOT be the board's own. A `usb` declaration for a device with
more than one port SHALL name an interface. A serial SHALL be printable ASCII, and the
board identifier SHALL be non-empty printable text.

#### Scenario: A malformed locator

- **WHEN** a board's description declares the channel `serial:00`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator, and no port is opened

#### Scenario: A locator of an unknown kind

- **WHEN** a board's description declares the channel `uart:0`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator, and no port is opened

#### Scenario: A duplicated locator

- **WHEN** a board's description declares `serial:0` twice
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator

#### Scenario: A self declaration names the control interface

- **WHEN** a board's description declares a `self` channel on the interface that carries its control link
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that declaration

#### Scenario: A carrier impersonates the board

- **WHEN** a board's description declares a `usb` channel whose vendor and product id are the board's own
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that declaration

### Requirement: The declared channels are recomputed for every binding attempt

The daemon SHALL recompute the channels declared for a board from its description for every
binding attempt, and SHALL store no merged result. It SHALL cache a board's description per
`hw_id` and control port, keep that cache when a control session is dropped, and discard it
when the board stops enumerating or enumerates on another port. A failed exchange SHALL NOT
be cached.

#### Scenario: A dropped session keeps the description

- **WHEN** a control exchange for a bound board fails and its session is dropped
- **THEN** the next channel command binds from the cached description without asking the board again

#### Scenario: A changed port discards the description

- **WHEN** the same `hw_id` enumerates on another control port
- **THEN** the daemon asks the board for its description again

### Requirement: A channel command waits for the board's description

A channel command that arrives before the description is known SHALL wait for it for a
bounded time, and SHALL fail as `channel-attribution-ambiguous` saying the board's
description is not yet known when no answer arrives within that bound or when the board
answers anything but a description, `unsupported-method` included. More than one
enumerated HAND board SHALL fail as `channel-attribution-ambiguous` without any board
being asked.

#### Scenario: The first command waits and succeeds

- **WHEN** a channel command runs right after a board was plugged in
- **THEN** it waits for the board's description and binds the channels the board declares

#### Scenario: A board that never answers

- **WHEN** the board does not answer the description request within the bound
- **THEN** the command fails as `channel-attribution-ambiguous` and says that the board's description is not yet known

#### Scenario: Two boards are refused without a read

- **WHEN** two distinct online HAND `hw_id`s are enumerated
- **THEN** the command fails as `channel-attribution-ambiguous` and no description request is sent
