# Spec Delta

## MODIFIED Requirements

### Requirement: Single-board channel attribution

The daemon SHALL bind channels only for exactly one distinct online HAND `hw_id`, after
repeated control-interface reports collapse, and one complete CH344 `1a86:55d5` interface
set. The MCU `hw_id` SHALL identify the board; CH344 serials SHALL be diagnostic only.
A valid cached manifest's `model` SHALL supply the displayed `dut`, otherwise `hw_id` SHALL.
The board's own serial interface SHALL take no part in deciding the binding: a board binds
with or without it.

#### Scenario: One board and one complete bridge

- **WHEN** one online HAND control interface reports `hw_id` `05B8FFD649769855` and CH344 interfaces `0`, `2`, `4`, and `6` are present exactly once
- **THEN** the daemon binds four channels to that `hw_id`, regardless of the CH344 serial value

#### Scenario: Configured board alias

- **WHEN** the uniquely bound board's valid cached package declares `model` `front-lock`
- **THEN** its channels carry `dut` `front-lock` while retaining the same `hw_id`, without consulting a host binding

#### Scenario: Board without the serial interface

- **WHEN** one online HAND control interface reports `hw_id` `05B8FFD649769855`, CH344 interfaces `0`, `2`, `4`, and `6` are present exactly once, and the board's USB device enumerates no interface `6`
- **THEN** the daemon binds the four CH344 channels to that `hw_id` and `swd:0` is `offline`

### Requirement: Ambiguous attribution is refused

A new attribution attempt with fewer than four required CH344 ports, distinct ports claiming
one required interface, distinct ports of the bound board claiming its interface `6`, missing
interface metadata, an unexpected interface, or multiple online HAND `hw_id`s SHALL fail as
`channel-attribution-ambiguous`. The daemon SHALL NOT open an ambiguous port or emit a partial
result; `--device` SHALL NOT bypass attribution.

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

### Requirement: Offline detection and automatic recovery

A previously bound channel that is neither reserved nor lent SHALL become `offline` when its board or CH344 disappears, or its port cannot be opened. The daemon SHALL close a failed handle, retain history, retry automatically, and resume capture after unique attribution and opening succeed. `swd:0` SHALL become `offline` when the bound board enumerates no interface `6` or its port cannot be opened, without affecting the four CH344 channels.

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

### Requirement: Canonical channels and aliases

Every bound board SHALL expose `serial:0` through `serial:3` and `swd:0`, in that order.
The cached manifest MAY give an ordinary channel command an alias and serial settings in its
entry for that channel. A lease SHALL instead resolve aliases and its effective baud rate
from the document the request's resolution selects. Uniqueness SHALL be judged within that
document alone, only its alias SHALL resolve in that context, and a spelling of the form
`serial:<digits>` or `swd:<digits>` SHALL be reserved and rejected. No per-DUT host binding
or override file SHALL contribute values.

#### Scenario: Unconfigured board

- **WHEN** a board with no valid package is bound
- **THEN** all five canonical channels are available with default serial settings and buffer capacities

#### Scenario: Alias resolves

- **WHEN** the cached manifest's entry assigns alias `burn` to `serial:0`
- **THEN** ordinary channel commands accepting `burn` operate on `serial:0` and report the canonical name in their results

#### Scenario: Settings without an alias

- **WHEN** a channel entry overrides only `baud_rate` and omits `alias`
- **THEN** the override is valid and the listed channel retains a null alias

#### Scenario: Plugin supplies the alias

- **WHEN** the cached manifest declares `com` for `serial:0`
- **THEN** an ordinary channel command accepting `com` resolves it to `serial:0` for that board

#### Scenario: Shadowed alias stops resolving

- **WHEN** the package's manifest declares `com` for `serial:0` and a matching local document's `serial:0` entry declares `console`
- **THEN** that command's lease resolves `console` to `serial:0` and refuses `com` as
  `channel-not-found`; ordinary channel commands still use the cached alias `com`, and the
  canonical spelling `serial:0` works in either context

#### Scenario: Aliases collide after merging

- **WHEN** the resolved document's entries for `serial:0` and `serial:1` both declare alias `com`
- **THEN** the document fails the document rules as `config-invalid` naming both channels

#### Scenario: Alias spelled like a locator is refused

- **WHEN** a product document gives `serial:1` the alias `swd:1`
- **THEN** the document fails as `config-invalid` naming that file

#### Scenario: The serial channel takes an alias

- **WHEN** the cached manifest's entry gives `swd:0` the alias `console`
- **THEN** ordinary channel commands accepting `console` resolve to `swd:0` and report the canonical name in their results

### Requirement: Channel listing

When a board is bound, `hand channel ls [--device <DEVICE>] [--json]` SHALL report five rows
in locator order with `dut`, `channel`, `alias`, `transport`, and `state`. The table headers
SHALL be `DUT`, `CHANNEL`, `ALIAS`, `TRANSPORT`, and `STATE`. `dut` SHALL be the package's
`model` when the board publishes a valid package, else its `hw_id`. No `warning` member
SHALL be emitted, because the command reads no document.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object whose sole member is a `channels` array, aliases use `null` when
  absent, transport is `serial`, and rows run from `serial:0` through `serial:3` and then `swd:0`

#### Scenario: Configuration warning in text mode

- **WHEN** the bound board's resolution fails and `hand channel ls` runs without `--json`
- **THEN** stderr carries no warning and stdout carries only the table, because the list reads no document

#### Scenario: Configuration warning in JSON mode

- **WHEN** the bound board's resolution fails and `hand channel ls --json` runs
- **THEN** the object has no `warning` member and `channels` lists the five rows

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

## ADDED Requirements

### Requirement: DUT serial interface mapping
The canonical channel `swd:0` SHALL map to the USB interface numbered `6` of the HAND board's own USB device, that is the interface whose vendor, product and serial equal those of the board's control interface, when that interface enumerates as a serial port. Attribution MUST NOT use tty names, COM names, or enumeration indexes to determine the locator.

#### Scenario: Interface 6 is the channel

- **WHEN** the bound board's USB device reports interface `6` as a serial port
- **THEN** that port is `swd:0` for that `hw_id`

#### Scenario: Another device's interface 6 is not the channel

- **WHEN** a serial port of another vendor or product, or with another serial, reports interface `6`
- **THEN** it is not `swd:0` of the bound board and no channel is bound to it

### Requirement: DUT serial channel settings
`swd:0` SHALL take the serial settings, the alias and the ring capacity of any other channel from the product document, except that its flow control SHALL be `none`: a document whose `swd:0` entry declares any other flow control SHALL fail validation as `config-invalid` naming the document and flow control.

#### Scenario: Flow control is refused in a product document

- **WHEN** a product document's `swd:0` entry declares `flow_control` `software` or `hardware`
- **THEN** the document fails validation as `config-invalid` naming the document and flow control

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
`swd:0` SHALL report `capturing` whenever its port is open, whether or not the board's debug lines currently carry the serial function. The daemon SHALL NOT infer or report that function. `send` SHALL report the bytes the port accepted, and `read` and `attach` SHALL deliver whatever the port yields.

#### Scenario: Lines carry SWD

- **WHEN** the bound board's debug lines carry the SWD function and `swd:0` is open
- **THEN** `swd:0` reports `capturing`, `hand channel send swd:0 "AT"` reports `sent` as `3`, and `read` returns nothing

#### Scenario: Lines carry the serial function

- **WHEN** the bound board's debug lines carry the serial function and a DUT sends `ok` at the configured line coding
- **THEN** `read` and `attach` on `swd:0` deliver those bytes

#### Scenario: A bit rate beyond the board's UART

- **WHEN** `swd:0` is configured with a bit rate above what the board's UART can produce
- **THEN** the channel opens, the board runs at its highest rate, and the host is told nothing
