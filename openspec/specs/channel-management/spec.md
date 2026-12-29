# channel-management Specification

## Purpose

Provides daemon-owned, continuously captured serial channels for one HAND board, with deterministic attribution from the board's own declarations and consistent buffered, interactive, and scripting interfaces.

## Requirements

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
`board`-device interface, missing interface metadata, several devices matching one
declaration, a description the daemon cannot trust, or multiple online HAND `hw_id`s SHALL
fail as `channel-attribution-ambiguous`. Two declared channels naming one control stream
SHALL fail the same way.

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

### Requirement: An ambiguous attribution opens nothing

The daemon SHALL NOT open an ambiguous port or emit a partial result; `--device` SHALL NOT
bypass attribution.

#### Scenario: An ambiguous attempt opens nothing

- **WHEN** an attribution attempt fails as `channel-attribution-ambiguous`
- **THEN** the daemon opens no port, emits no partial result, and `--device` does not bypass the failure

### Requirement: Channel discovery failures

USB enumeration faults and invalid HAND control-interface identity metadata SHALL surface as `device-discovery-failed`; they SHALL NOT be relabeled as attribution ambiguity or produce partial channel output.

#### Scenario: USB enumeration fails

- **WHEN** the host cannot enumerate serial metadata for a channel command
- **THEN** the command fails as `device-discovery-failed` and opens no channel port

#### Scenario: HAND identity is malformed

- **WHEN** a HAND control interface has a missing or malformed `hw_id`
- **THEN** channel discovery fails as `device-discovery-failed` using the existing identity validation rule

### Requirement: Daemon-owned capture survives clients and link loss

The daemon SHALL own each channel handle and bounded ring independently of CLI processes. Capture SHALL continue without attachments except while a channel is reserved or lent. Rings SHALL survive detach, offline, reservation, and lent intervals and SHALL be discarded on daemon exit.

#### Scenario: No client is attached

- **WHEN** bytes arrive while no `channel attach` client, channel reservation, or active lease exists
- **THEN** the daemon appends them to the channel ring for later reads

#### Scenario: Client detaches

- **WHEN** an attachment closes after earlier bytes were captured, its connection owns no lease, and no acquisition reserves the channel
- **THEN** the daemon keeps capturing and retains the ring without starting a new channel lifecycle

#### Scenario: Lease pauses capture

- **WHEN** a channel enters `lent` after earlier bytes were captured
- **THEN** the daemon closes its handle and stops appending bytes while retaining the pre-lease ring

#### Scenario: Daemon restarts

- **WHEN** the daemon stops and a new daemon starts
- **THEN** no capture bytes or lease from the previous daemon are reported as retained state

### Requirement: Bounded capture history

Each channel SHALL retain at most its configured ring capacity, defaulting to 4 MiB. When full, the oldest bytes SHALL be discarded so memory remains bounded.

#### Scenario: Ring wraps

- **WHEN** more than the configured capacity arrives without being read
- **THEN** a subsequent `--tail all` returns only the most recent retained bytes in original order

### Requirement: Offline detection and automatic recovery

A previously bound channel that is neither reserved nor lent SHALL become `offline` when
its board or its declared device disappears, or its port cannot be opened. The daemon
SHALL close a failed handle, retain history, retry automatically, and resume capture after
unique attribution and opening succeed.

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

#### Scenario: A declared device disappears

- **WHEN** a bound board whose declared external device stops enumerating while the board itself remains
- **THEN** the channels that device carried become `offline`, the board's own channels keep their states, and reconciliation retries

### Requirement: A channel goes offline with its interface or its control session

A channel on the board's own USB interface SHALL become `offline` when the board enumerates
no such interface or its port cannot be opened; a channel on a control stream SHALL become
`offline` when its board's control session is down or `stream.open` is refused, and SHALL
reopen when the session returns. Neither affects the board's other channels.

#### Scenario: Firmware without the serial interface

- **WHEN** a bound board enumerates its CH344 bridge completely but no interface `6`
- **THEN** `swd:0` is `offline`, the four CH344 channels keep their own states, and reconciliation keeps retrying `swd:0`

#### Scenario: The control session drops

- **WHEN** a bound board's control session fails and is dropped
- **THEN** its control-stream channels become `offline` with their rings retained, its USB-endpoint channels keep capturing, and the streams reopen when a new session is established

#### Scenario: A stream the board refuses

- **WHEN** the daemon opens a declared control stream and the board answers `invalid-params`
- **THEN** that channel becomes `offline` with a reason naming the board's answer, and the board's other channels keep their states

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

### Requirement: Canonical channels and aliases

Every bound board SHALL expose exactly the locators declared for it, in locator order. The
cached manifest MAY give an ordinary channel command an alias and the settings its transport
defines in that channel's entry.

#### Scenario: Unconfigured board

- **WHEN** a board with no valid package is bound
- **THEN** all its declared channels are available with their transport's built-in default settings and buffer capacities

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

#### Scenario: A board declares a word beyond the original two

- **WHEN** a board's description declares `i2c:0` and `serial:4`, and a command names `i2c:0`
- **THEN** the command addresses that channel by the locator exactly as declared, and the word `i2c` decides nothing beyond naming it

### Requirement: A name that addresses no declared channel is refused

A request naming an undeclared locator, or an alias the resolved document gives an
undeclared channel, SHALL fail as `channel-not-found` naming the declared locators; any
other name that is not a declared locator or an alias of one SHALL fail as
`channel-not-found`, addressing no channel.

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

### Requirement: A lease resolves aliases from its selected document

A lease SHALL instead resolve aliases and its effective baud rate from the document the request's
resolution selects. Uniqueness SHALL be judged within that document alone, only its alias SHALL
resolve in that context, and a spelling of the form `serial:<digits>` or `swd:<digits>` SHALL be
reserved and rejected. No per-DUT host binding or override file SHALL contribute values.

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

### Requirement: Bind-time channel settings come from the cached package

The channel settings a board's channels open with at bind time SHALL come from the cached
package's manifest, because binding is the daemon's own action and consults no working
directory.

#### Scenario: Warning after recovery

- **WHEN** the failure is fixed by a publish and a later request follows
- **THEN** the board rebinds with the new package's settings, and that request resolves the new document

### Requirement: A lease lends at the selected document's baud rate

A lease SHALL lend at the baud rate of the document the requesting command's resolution selects.

#### Scenario: The lease lends at the selected document's rate

- **WHEN** a request's resolution selects a document whose entry for a channel sets a `baud_rate` different from the cached manifest's entry
- **THEN** the lease lends at the selected document's rate

### Requirement: Invalid configuration never blocks a command

A board whose package failed validation SHALL still bind its channels: `ls`, `read`, `attach` and
`send` SHALL answer with the built-in defaults, and the failure SHALL be reported to the command
that needs the document (`call`, `download`, a lease), not to the channel commands.

#### Scenario: Conflicting aliases

- **WHEN** two channels of the cached manifest claim alias `burn`
- **THEN** the package fails validation, the board binds with the built-in defaults, and `hand call` fails as `config-invalid` naming the package path

#### Scenario: Broken file after a valid load

- **WHEN** a board bound with its package's entries and a later request's `.hand/plugin.json` fails a document rule
- **THEN** `ls`, `read`, `attach` and `send` keep answering with the package's settings, and `hand call` fails as `config-invalid` naming the document

#### Scenario: Invalid configuration at daemon start

- **WHEN** the first enumeration finds a board whose package failed validation
- **THEN** `ls`, `read`, `attach` and `send` answer with the default settings and `hand call` fails as `config-invalid` hinting `hand device setup`

#### Scenario: Warning is not repeated

- **WHEN** the same resolution failure meets three consecutive requests
- **THEN** it is reported to each request that needs the document, and `channel ls` carries no warning

### Requirement: Channel configuration values

`baud_rate` SHALL be a nonzero `u32`; `buffer_bytes` SHALL be a positive integer fitting the host `usize`, with sub-64-KiB values allowed. `line_ending` SHALL be a JSON string whose decoded UTF-8 bytes are appended, and SHALL be valid when empty. Each field SHALL come from the document entry that names it - the cached manifest's at bind time, the resolved document's for a lease - else from the built-in default: 115200 baud, 8 data bits, no parity, one stop bit, no flow control, LF, 4 MiB ring.

#### Scenario: Invalid numeric values

- **WHEN** baud or capacity is zero, negative, or overflows its accepted representation
- **THEN** the document fails as `config-invalid` naming the file

#### Scenario: Small capture capacity

- **WHEN** `buffer_bytes` is a positive value smaller than 64 KiB
- **THEN** the capacity is valid and the ring remains bounded to that size

#### Scenario: Driver rejects a valid baud value

- **WHEN** the document supplies a nonzero `u32` baud rate that the serial driver cannot apply
- **THEN** the affected channel becomes `offline` at open time rather than being misreported as a
  malformed document

#### Scenario: Product default applies

- **WHEN** the cached manifest declares 921600 baud for `serial:0`
- **THEN** that channel opens at bind time at 921600 with the other fields at their built-in defaults

#### Scenario: Per-DUT override wins

- **WHEN** a requesting command's `.hand/plugin.json` matches the board's package by `model` and its `serial:0`
  entry declares 115200 where the cached manifest declares 921600
- **THEN** that command's lease lends the channel at 115200, because the local document is the resolved one

#### Scenario: Neither declares the field

- **WHEN** the resolved document's entry omits `parity`
- **THEN** that channel opens with no parity

### Requirement: DUT selection

Channel commands SHALL take `--device <DEVICE>` as a 16-digit `hw_id`, SHALL use the sole
enumerated board when it is omitted, and SHALL NOT let the flag override attribution
ambiguity. An unmatched selector SHALL fail as `channel-not-found`. `--dut` SHALL NOT be
accepted.

#### Scenario: Optional DUT on one board

- **WHEN** one board is bound and the caller omits `--device`
- **THEN** the command addresses that board without additional selection

#### Scenario: DUT does not match

- **WHEN** `ls`, `read`, `attach` or `send` gets `--device 05B8FFD649769855` and no such board enumerates
- **THEN** the command fails as `channel-not-found` and performs no channel I/O

#### Scenario: Selection without hardware

- **WHEN** `hand channel read serial:0 --device 05B8FFD649769855` runs and that board does not enumerate
- **THEN** the command fails as `channel-not-found` and reads nothing, because there is no file to select from

#### Scenario: Selector matches nothing

- **WHEN** `hand channel read serial:0 --device nope` names no enumerated `hw_id`
- **THEN** the command fails as `channel-not-found` and reads nothing

#### Scenario: Selector matches two files

- **WHEN** two boards enumerate and the caller omits `--device`
- **THEN** the command fails as `channel-attribution-ambiguous`, names both boards, and reads nothing

#### Scenario: The old spelling is refused

- **WHEN** `hand channel read serial:0 --dut front-lock` runs
- **THEN** the argument parser rejects `--dut` with exit status `2`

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

### Requirement: The listing's `dut` and `transport` values

`dut` SHALL be the package's `model` when the board publishes a valid package, else its
`hw_id`. `transport` SHALL be the declared transport's name.

#### Scenario: Plugin degradation warning in JSON mode

- **WHEN** the board's package is `Invalid` and `hand channel ls --json` runs
- **THEN** the object has no `warning` member and the rows carry `dut` equal to the board's `hw_id`

#### Scenario: Plugin degradation warning in text mode

- **WHEN** the board's package is `Invalid` and `hand channel ls` runs without `--json`
- **THEN** one table goes to stdout with `hw_id` in the `DUT` column and stderr carries no notice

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

### Requirement: Tail selection

The CLI SHALL accept `all`, a non-negative byte count, or a `k`/`M` binary-suffixed count for `--tail <TAIL>` and reject malformed values before daemon startup. The daemon SHALL reject malformed IPC tails as `invalid-request` and clamp oversized valid tails to retained history.

#### Scenario: Tail forms

- **WHEN** the caller supplies `4096`, `4k`, `2M`, or `all`
- **THEN** the respective suffix is interpreted as bytes, KiB, MiB, or all retained bytes

#### Scenario: Tail exceeds history

- **WHEN** `--tail 4M` requests more bytes than the ring retains
- **THEN** all retained bytes are returned without error

#### Scenario: Invalid CLI tail

- **WHEN** the caller supplies a negative, fractional, empty, or unknown-suffix tail
- **THEN** argument parsing rejects the invocation before daemon startup or channel I/O

#### Scenario: Invalid IPC tail

- **WHEN** another IPC client supplies a malformed tail directly
- **THEN** the daemon answers `invalid-request` and performs no channel I/O

### Requirement: Buffered channel reads

`hand channel read <CHANNEL>` SHALL non-destructively read retained bytes, defaulting to `--tail 4k`; `--tail 0` SHALL return an empty payload. Unless a global configuration, discovery, or attribution failure blocks the command, it SHALL remain readable while offline, reserved, or lent and SHALL write raw bytes without an added newline by default.

#### Scenario: Repeated read

- **WHEN** the same channel is read twice without new bytes arriving
- **THEN** both reads return the same selected bytes and neither consumes them

#### Scenario: Offline history

- **WHEN** an offline channel retains bytes matching the requested tail
- **THEN** `read` returns those bytes successfully rather than requiring an open port

#### Scenario: Frozen lent history

- **WHEN** a lent channel retains bytes captured before the lease and no global configuration, discovery, or attribution failure blocks reading
- **THEN** `read` returns those bytes without claiming to include the unobserved lease window or output received only by an external tool

#### Scenario: JSON read

- **WHEN** `read --json` succeeds
- **THEN** stdout is one object with exactly `dut`, `channel`, and base64 `data` fields

### Requirement: Attachment stream

`hand channel attach <CHANNEL>` SHALL connect stdin to writes and received bytes
to stdout, default to `--tail 0`, deliver replay before live bytes, and allow
concurrent attachments. A lease or pending reservation SHALL fail new attachments
at once, while existing attachments stay connected and wait for same-board
recovery without another attach or replay.

#### Scenario: Replay joins live capture

- **WHEN** an attachment requests a nonempty tail while new bytes arrive and no lease is being acquired
- **THEN** each selected replay byte and each subsequent live byte is delivered once, in capture order, without a gap or duplicate at the boundary

#### Scenario: Multiple attachments

- **WHEN** two clients attach to one channel without a lease
- **THEN** both receive captured bytes and either client can write without obtaining exclusive ownership

#### Scenario: Attach while offline

- **WHEN** a known channel is offline and neither reserved nor lent
- **THEN** attach delivers any requested retained tail and remains attached to receive bytes if capture resumes

#### Scenario: Lease closes attachments

- **WHEN** lease acquisition reaches the point that previously closed a channel's existing attachments, and the channel is reserved and then successfully lent
- **THEN** those attachments remain connected, already-issued pre-reservation bytes remain deliverable, no new capture delivery starts after reservation, and each attachment waits for its channel to recover

#### Scenario: Attach while lent

- **WHEN** a known channel is lent or reserved for a pending lease
- **THEN** attach fails immediately as `channel-lent` rather than waiting for release or starting replay

#### Scenario: Client closes

- **WHEN** one attachment's process or connection closes
- **THEN** that attachment detaches, other attachments remain usable, and daemon capture continues unless an owned lease is also being released

#### Scenario: Attachment cannot keep up

- **WHEN** one attachment exhausts its fixed 4 MiB delivery capacity
- **THEN** only that attachment closes with `channel-client-too-slow`, while capture and other attachments continue

#### Scenario: Raw mode with recording and JSONL

- **WHEN** raw mode is active together with `--record`, `--json`, or a nonempty `--tail`
- **THEN** replay still precedes live bytes, the record file still holds received bytes only, JSON mode still emits one object per payload, and escape handling applies to stdin only

#### Scenario: Same connection resumes without replay

- **WHEN** the lease ends and the same bound channel successfully reopens
- **THEN** the original attachments receive subsequent captured bytes once on their original connections, without replaying their selected tails or reopening/truncating their record files

#### Scenario: Acquisition rolls back before commit

- **WHEN** a reservation safely rolls back without committing a lease and ordinary same-board capture recovers
- **THEN** existing attachments remain usable without reconnection and receive no `lent`, `released`, or `resumed` lifecycle notification for that uncommitted acquisition

#### Scenario: Closure remains uncertain

- **WHEN** an acquisition has no definitive close acknowledgement and cannot safely roll back
- **THEN** existing attachments remain waiting, no successful lending or recovery is announced, and retaining the attachments does not authorize reopening the reserved ports

### Requirement: Raw terminal mode

On a terminal stdin, attach SHALL hold that terminal in raw mode for the whole
attachment, acknowledgement through replay, with no way to disable it, and
SHALL restore the mode it found on every exit path where the terminal still
exists; a failed restore SHALL be `internal`, or the earlier failure where one
was reported. Non-terminal stdin SHALL never be made raw and SHALL NOT get
handlers, and its console mode SHALL NOT be read or changed.

#### Scenario: Terminal is raw by default

- **WHEN** a user attaches with stdin on a terminal, on any platform, and no option is given
- **THEN** that terminal is in raw mode from the attach acknowledgement, through replay, until the attachment ends, and no flag or configuration was needed

#### Scenario: Terminal is restored

- **WHEN** an attachment ends by ordinary close, by `Ctrl-A Ctrl-C`, by a daemon or local failure, by a panic, by a signal on Unix, or by a console control event on Windows
- **THEN** the terminal is in exactly the mode it had before the attachment, with a console that is already being destroyed scoped out by "A platform-raised exit restores the mode"

#### Scenario: Piped stdin is untouched

- **WHEN** stdin is a pipe, file, or other non-terminal, with or without `0x01` bytes in it
- **THEN** no terminal mode is read or changed, every byte reaches the daemon unchanged, and end of file still ends the attachment as before

### Requirement: Escape prefix

In raw mode the daemon SHALL receive the typed bytes except `0x01`, an escape
prefix resolved across reads: `Ctrl-A Ctrl-C` ends the attachment with status
0 after the bytes already emitted from that read, discarding the rest of it;
`Ctrl-A Ctrl-A` sends one `0x01`; any other follower sends itself; an
unmatched prefix is dropped; surrounding bytes keep their order, and a read
with no byte sends no input. `Ctrl-C`, `Ctrl-D`, `Ctrl-Z` and `Ctrl-\` alone
SHALL be ordinary data.

#### Scenario: Escape prefix passes a byte through

- **WHEN** the user types `Ctrl-A Ctrl-A`, and separately `Ctrl-A` followed by any other byte other than `Ctrl-C`
- **THEN** the daemon receives one literal `0x01` for the first, and exactly that following byte for the second, with no prefix and no loss of the bytes before or after them

#### Scenario: Escape prefix spans reads

- **WHEN** `Ctrl-A` is the last byte of one stdin read and its follower arrives in a later read
- **THEN** the escape is resolved from the follower alone, and the surrounding bytes keep capture order

#### Scenario: Incomplete escape at the end

- **WHEN** input ends, the connection closes, or an error ends the attachment while a `Ctrl-A` is awaiting its follower
- **THEN** that prefix is dropped and no bare `0x01` reaches the channel

#### Scenario: Exit sequence

- **WHEN** the user types `Ctrl-A Ctrl-C`
- **THEN** the attachment stops reading stdin, detaches through its ordinary close path, restores the terminal, and the process exits with status 0 once the terminal is restored; a failed restore is `internal`, not a clean exit

#### Scenario: Control bytes are data

- **WHEN** the terminal is raw and the user types `Ctrl-C`, `Ctrl-D`, `Ctrl-Z` or `Ctrl-\` without the prefix
- **THEN** each is delivered to the daemon as its byte, no signal is raised, no end-of-file is produced, and the attachment stays attached

### Requirement: Attachment recording

`attach --record <FILE>` SHALL create or truncate the file and record the same received replay and live bytes as raw stdout. Recording SHALL exclude local stdin data and remain raw binary when `--json` is used. Lifecycle notices, timestamps, and input-refusal warnings SHALL NOT enter the recording.

#### Scenario: JSON attachment with recording

- **WHEN** an attachment uses both `--record capture.bin` and `--json`
- **THEN** stdout is JSONL while `capture.bin` contains only the received binary bytes

#### Scenario: Recording spans a lease

- **WHEN** a recorded attachment receives bytes before lending and after same-board recovery
- **THEN** one uninterrupted record file contains those captured bytes in order, without lifecycle text, rejected input, synthetic gap bytes, or repeated history

### Requirement: Channel writes

`channel send` SHALL require either UTF-8 `<TEXT>` or `--raw <HEX>`. Text SHALL append the configured line ending, defaulting to LF; raw hex SHALL be even-length and unmodified. A successful result SHALL report actual bytes written, including any line ending. Offline, reserved, or lent writes SHALL fail without queueing.

#### Scenario: Text write

- **WHEN** an unconfigured channel receives `hand channel send serial:0 "AT"`
- **THEN** the daemon writes bytes `41 54 0a` and reports `sent` as `3`

#### Scenario: Raw write

- **WHEN** the caller sends `--raw "01030d0a"`
- **THEN** exactly bytes `01 03 0d 0a` are written with no appended line ending

#### Scenario: Conflicting or absent input

- **WHEN** both `<TEXT>` and `--raw` are supplied, neither is supplied, or hex is malformed
- **THEN** argument parsing rejects the command before daemon startup or channel I/O

#### Scenario: Offline write

- **WHEN** send targets an offline channel that is neither reserved nor lent
- **THEN** it fails as `channel-offline`, queues no delayed write, and emits no success payload

#### Scenario: Lent write

- **WHEN** send targets a lent channel or one reserved for a pending lease
- **THEN** it fails as `channel-lent`, queues no delayed write, and performs no worker write

### Requirement: Channel JSON output

`channel ls` and `read` SHALL follow their list and object JSON shapes. Successful `send --json` SHALL return exactly `dut`, `channel`, and `sent`. Binary JSON payloads SHALL use base64; default `read` and `send` output SHALL NOT use JSON framing.

#### Scenario: Send result

- **WHEN** `hand channel send burn "AT" --json` writes three bytes to `serial:0`
- **THEN** stdout is one object equivalent to `{"dut":"front-lock","channel":"serial:0","sent":3}`

### Requirement: Attachment JSONL streaming

With `attach --json`, the payload of each received `channel.data` notification SHALL become one JSON object line with exactly `dut`, `channel`, and base64 `data`. Attachment stdin SHALL remain raw bytes rather than JSONL. `channel.lease` and `channel.inputRefused` notices SHALL be rendered only on stderr and SHALL NOT add objects or fields to stdout.

#### Scenario: Binary chunk

- **WHEN** an attachment in JSON mode receives bytes `00 ff 0a`
- **THEN** stdout emits one JSONL object whose `data` decodes from base64 to those exact bytes

#### Scenario: Lease notices do not change JSON framing

- **WHEN** an attachment in JSON mode waits through lending, release, and recovery
- **THEN** stdout contains only the existing three-field channel-data objects, and timestamped lifecycle progress appears on stderr

### Requirement: Channel IPC methods

The daemon SHALL expose `channel.list`, `channel.read`, `channel.attach`, `channel.send`, `channel.lend`, and `channel.release`. Existing methods SHALL accept optional `dut` plus `channel` and `tail` as applicable. Binary writes SHALL use base64 `data` and boolean `append_line_ending`. Lend/release SHALL be internal request methods, not public CLI commands or notifications.

#### Scenario: Method names are namespaced

- **WHEN** a client calls any of the six channel methods with an id
- **THEN** the daemon dispatches it in the channel group and returns the specified result shape or a structured error without partial success

#### Scenario: Lease methods require requests

- **WHEN** `channel.lend` or `channel.release` arrives without an id
- **THEN** the daemon answers `invalid-request` and performs no lease state change

#### Scenario: No public lease CLI

- **WHEN** the `hand channel` command surface is inspected
- **THEN** it contains no user-level `lend` or `release` command even though the internal IPC methods exist

#### Scenario: Unknown channel

- **WHEN** a request names neither a valid canonical channel nor a configured alias
- **THEN** the daemon answers `channel-not-found` and performs no port I/O or lease state change

### Requirement: Attachment notifications

An accepted `channel.attach` SHALL use its dedicated connection for daemon `channel.data`,
`channel.lease`, and `channel.inputRefused`, plus client `channel.input` and
`channel.inputEnd`. Data and input SHALL carry base64 payloads; input-end SHALL carry none.
Input while reserved, lent, or recovering SHALL be refused with `channel.inputRefused` and
never written; after a successful lend, no queued input SHALL write to the leased port.

#### Scenario: Live daemon data

- **WHEN** captured bytes are available after an attachment starts and before any lease reservation
- **THEN** the daemon sends `channel.data` with the bound DUT, canonical channel, and base64 data

#### Scenario: Interactive client input

- **WHEN** an attached client sends `channel.input` while its channel is capturing and not reserved
- **THEN** the daemon decodes and writes its bytes to the attached channel without appending a line ending

#### Scenario: End of input is announced

- **WHEN** an attached client sends one `channel.inputEnd` notification without an id
- **THEN** the daemon answers nothing, finishes the delivery it already holds for that attachment, closes the connection, and refuses any `channel.input` that arrives after the announcement as `invalid-request` without writing it

#### Scenario: Input races lease acquisition

- **WHEN** attachment input was queued before lease reservation or arrives after reservation
- **THEN** pre-reservation queued input may finish before the close acknowledgement, later input is refused with `channel.inputRefused`, and no input writes after lend succeeds

#### Scenario: Notification connection closes

- **WHEN** the dedicated attachment connection closes
- **THEN** its subscription is removed while the daemon and other client connections continue operating

#### Scenario: Client attempts to send a lifecycle notification

- **WHEN** a client sends `channel.lease` on its attachment connection
- **THEN** the daemon refuses it as `invalid-request` without changing any lease or writing any channel bytes

### Requirement: Channel lend request modes

`channel.lend` SHALL use omitted `channels` for automatic download mode and an explicit
nonempty array for direct group mode; empty/null SHALL be invalid-request. Required cwd
SHALL be absolute.

#### Scenario: Invalid group is rejected

- **WHEN** channels is explicitly empty/null, supplied aliases resolve to a duplicate,
  holder is empty, cwd is relative or required parameters are malformed
- **THEN** the daemon answers `invalid-request`, closes no handle and creates no lease

### Requirement: Channel lend board selection

Both modes SHALL select only a currently enumerated control-port board by hw_id, or the
sole such board when the selector is omitted. A retained UART binding/lifecycle SHALL NOT
select an absent board for a new lend; an absent explicit hw_id or empty enumeration SHALL
fail as channel-not-found before package waiting, handle closure or grant. Direct groups'
offline-UART allowance SHALL require their board to remain enumerated.

#### Scenario: Bound offline channel is lent

- **WHEN** a known bound channel is offline and a direct group lend has no conflict
- **THEN** group lending may succeed without opening it; this does not guarantee external
  opening and does not override download's separate offline-channel preflight

### Requirement: Channel lend resolution, commit and result

The daemon SHALL resolve the document/target before closure or grant. Borrowed UART groups
SHALL commit atomically after all closures are acknowledged. Success SHALL return lease, hw_id,
dut, canonical channels and resolved document; no-UART automatic mode SHALL return an empty
channels array under one board download lease.

#### Scenario: Successful group lend

- **WHEN** a valid request supplies its absolute `cwd`, optional board/target selectors,
  canonical names or aliases in `channels` and a nonempty `holder`
- **THEN** every resolved target is reserved without duplicates, handles close before success,
  and the result carries `lease`, `hw_id`, `dut`, canonical-channel-sorted `channels` with
  `channel`/`port`, and `document` with source, target, download facts, image base and entries

#### Scenario: Conflict rejects the whole group

- **WHEN** any requested channel is lent or reserved, including an identical owner retry
- **THEN** the whole request fails as `channel-lent`, issues no new token and lends no nonconflicting member

#### Scenario: Close acknowledgements gate commit

- **WHEN** one target has not acknowledged its handle closure
- **THEN** no success or partial group is published; unrelated operations continue and commit waits for every acknowledgement

#### Scenario: Close outcome is uncertain

- **WHEN** acquisition cannot obtain definitive closure acknowledgement for every target
- **THEN** it neither succeeds nor reopens affected ports; cancellation or lost acknowledgement alone authorizes no rollback

### Requirement: Lease ownership and release

A lease SHALL belong to its IPC connection and opaque token. `channel.release` SHALL supply that token in its string `lease` parameter and require the owning connection, be idempotent for the owner's completed token, and prevent stale releases. Disconnect and abort cleanup SHALL release owned leases without timers or force release.

#### Scenario: Explicit release result

- **WHEN** the owner releases an active token with an id
- **THEN** the result contains exactly `lease` and its canonical `channels` array, and the lease ceases to own those channels

#### Scenario: Repeated release is idempotent

- **WHEN** the same connection releases the same completed token again
- **THEN** it returns the same successful result and does not affect any newer lease

#### Scenario: Stale token cannot release a new lease

- **WHEN** a channel has been released and subsequently acquired under a new token
- **THEN** replaying the old token does not release the new lease

#### Scenario: Wrong owner or unknown token

- **WHEN** another connection releases an active token, or a token is unknown and not in the caller's completed records
- **THEN** the active foreign lease fails as `channel-lent`, the unknown token fails as `invalid-request`, and no lease changes

#### Scenario: Connection closes

- **WHEN** an owner connection reaches EOF, fails, or its process exits
- **THEN** all of its active leases are automatically released through the same recovery path

#### Scenario: Connection task is aborted

- **WHEN** a connection task cannot run its normal asynchronous cleanup
- **THEN** a synchronous drop fallback enqueues owner disconnection and the manager asynchronously releases its leases without reopening during daemon shutdown

#### Scenario: Owner remains connected but idle

- **WHEN** time passes while an owner remains connected without releasing
- **THEN** its lease remains active because no lease timeout or force-release operation is provided

#### Scenario: Lease lifecycle is logged

- **WHEN** a lease is acquired or released
- **THEN** the daemon logs its lease id, `hw_id`, canonical channels, holder, and explicit or connection-closed reason

### Requirement: Lease recovery and unobserved interval

Release SHALL atomically remove the lease and immediately trigger reconciliation, without waiting for capture to resume. Same-board recovery SHALL retain the pre-lease ring. The lent interval SHALL remain an unobserved gap with no invented bytes.

#### Scenario: Release triggers immediate recovery

- **WHEN** an owner releases a lease while its original binding remains available
- **THEN** reconciliation and opening are triggered immediately, and release success does not claim that `capturing` has already been reached

#### Scenario: Recovery open fails

- **WHEN** the port cannot be opened after release
- **THEN** the channel is `offline` and ordinary automatic retry continues

#### Scenario: Same-board capture resumes

- **WHEN** the original `hw_id` returns or remains bound and the port opens after release
- **THEN** new capture appends to the retained pre-lease ring after the unobserved gap

#### Scenario: Frozen ring excludes external output

- **WHEN** an external tool exchanges bytes directly with the port during a lease
- **THEN** daemon reads do not claim to contain those bytes and no placeholder bytes are inserted

#### Scenario: Shutdown does not reopen

- **WHEN** daemon shutdown cleans up a still-connected lease owner
- **THEN** lease cleanup does not trigger a new port open while the daemon is stopping

### Requirement: A reserved or lent UART survives hardware changes

Hotplug and attribution changes SHALL NOT offline, reopen, resize, remap or retire a
reserved or lent UART before its acquisition resolves or its lease ends. A different
hw_id SHALL NOT inherit a pending/active lease or its ring.

#### Scenario: Original hardware disappears and returns

- **WHEN** the original board or bridge disappears and later returns while a lease is active
- **THEN** its UART remains lent with its old ring/settings and release uses safe latest same-board attribution for recovery

#### Scenario: Different board appears during acquisition or a lease

- **WHEN** a singleton snapshot reports a different hw_id while a group is reserved or any lease is active
- **THEN** the old lifecycle retains reserved/lent ports, settings and rings, other channels become offline, and no lease or attachment transfers to the new board

#### Scenario: Configuration changes during a lease

- **WHEN** cached serial settings or ring capacity change while a UART is lent
- **THEN** reconciliation defers those changes for that channel until release

### Requirement: Release stays available through discovery failures

Existing lease release and
connection cleanup SHALL remain available through discovery/attribution/document errors.

#### Scenario: Release through global failures

- **WHEN** discovery, attribution or document resolution is failing while a lease is active
- **THEN** its owner can release and disconnect cleanup can proceed without opening an unsafe port

### Requirement: New lends and replacement lifecycles

Retaining an old lifecycle SHALL NOT authorize a new lend to its absent board; all new
lends SHALL use current control-port enumeration and the current per-session package.
The replacement UART lifecycle SHALL start with fresh rings only after the old
lifecycle's final lease/reservation has ended.

#### Scenario: Release after replacement

- **WHEN** two direct groups were acquired on the old board before it departed and a different hw_id is now the singleton board
- **THEN** releasing the first keeps the other lease and old rings intact; releasing the final lease permits the replacement's fresh lifecycle without reusing old capture

#### Scenario: An absent retained board cannot receive a new lend

- **WHEN** an old UART lifecycle is retained for active leases but its board no longer enumerates and a new lend explicitly names its hw_id
- **THEN** either mode fails channel-not-found before package waiting, closes no handle and grants no token, while existing leases remain releasable

#### Scenario: An empty enumeration has no selection fallback

- **WHEN** no control-port board enumerates but a UART lifecycle is retained and a new lend omits its selector
- **THEN** it fails channel-not-found rather than selecting the retained lifecycle

### Requirement: Lease after daemon restart

Leases and rings SHALL NOT survive daemon restart. A new daemon SHALL use ordinary attribution and exclusive-open/offline retry. This is best-effort interoperability, not a promise to respect a previous owner's lease or wait for a tool's final close.

#### Scenario: Restart while an external tool holds a port

- **WHEN** a new daemon starts while an external tool exclusively holds a formerly leased port
- **THEN** ordinary open failure makes the channel offline and retry continues after attribution succeeds

#### Scenario: External tool does not exclude other openers

- **WHEN** an external tool opens non-exclusively or closes and reopens during its operation
- **THEN** the new daemon may attempt or complete an open, and no cross-restart mutual-exclusion guarantee is claimed

#### Scenario: Restart discards lease history

- **WHEN** a new daemon starts after the previous daemon exits
- **THEN** previous tokens are unknown and previous ring bytes are unavailable

### Requirement: State-reporting commands wait for open attempts in flight

A reconciliation answering `channel.list`/`channels`, or serving `channel.send`, SHALL
wait at most 300 ms for an open attempt in flight on the bound lifecycle to stop being in
flight - its `Opened` or failure applied - and SHALL return at that point or when the
bound expires. The wait SHALL precede those commands' own checks. A reconciliation that
finds no attempt in flight SHALL wait for nothing, and the bound SHALL bound what one
command waits.

#### Scenario: Cold start reports capture, not a race

- **WHEN** a board has just bound, a state-reporting reconciliation finds its first open attempts in flight, and every port opens before the bound
- **THEN** the command waits and reports `capturing` rows rather than `offline` ones

#### Scenario: An attempt in flight delays the answer

- **WHEN** a state-reporting command reconciles and finds an open attempt in flight, and nothing else fails first
- **THEN** its answer is produced after that attempt stops being in flight instead of before it

#### Scenario: A send pays the wait before its own checks

- **WHEN** `channel.send` reconciles while an open attempt is in flight, and its target is lent or unknown
- **THEN** it pays at most the bound before reporting `channel-lent` or `channel-not-found`

#### Scenario: An attempt that never answers

- **WHEN** an open attempt neither opens nor fails
- **THEN** the command returns within the bound with those channels `offline`

### Requirement: A failed open ends the wait with its detail

An open that fails SHALL end the wait at that failure: the command answers before the
bound, and the daemon's recorded detail for that channel - the detail its status rows
carry, which `channel.list` rows do not - SHALL stay that error's detail as before the
wait existed; `channel.send` keeps its own existing refusal detail. The wait SHALL NOT retry, mask a
reason, or hold channel state across an await.

#### Scenario: A failed open is reported at once

- **WHEN** an open returns an error while a state-reporting command waits
- **THEN** the command answers before the bound and the daemon's status-row detail for that channel is that error's detail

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

### Requirement: A platform-raised exit restores the mode

A terminal held raw SHALL be restored before the process ends when the platform,
rather than the user, ends the attachment, wherever that terminal still exists.
On Windows a console control event that cannot become channel data SHALL restore
the console mode it found and then let the platform's own handling proceed; a
console that is already being destroyed is not promised a restore.

#### Scenario: A Windows console control event restores the console

- **WHEN** the platform raises `Ctrl-Break`, logoff or shutdown while a Windows attachment holds the console raw and the console still exists
- **THEN** the console mode found on entry is restored before the process ends, and the process keeps the platform's own status

#### Scenario: A console interrupt is channel data

- **WHEN** the user presses `Ctrl-C` while a Windows attachment holds the console raw
- **THEN** no console control event is raised for it, `0x03` reaches the channel as data, and the attachment stays attached

### Requirement: Unix signals exit with their own number

On Unix, `SIGINT`, `SIGTERM`, `SIGHUP` and `SIGQUIT` SHALL exit the attachment
with status `128 + the signal number`, with handlers installed before the
terminal is made raw, so the mode is restored by the same exit.

#### Scenario: Unix signal exits with its number

- **WHEN** an attachment is signalled with `SIGINT`, `SIGTERM`, `SIGHUP` or `SIGQUIT` on Unix
- **THEN** the terminal is restored and the process exits with status `128 + the signal number`

### Requirement: End of input finishes the delivery

When stdin ends, attach SHALL stop sending input, announce end of input on the
attachment connection, and keep reading until the daemon closes, answers the
announcement in a way that cannot honour it, or the bounded wait expires. For a
daemon that accepts the announcement, attach SHALL deliver every byte already
issued for that attachment before exiting `0`.

#### Scenario: End of input on a pipe or file

- **WHEN** stdin is a pipe or file that reaches its end while the daemon has already issued `channel.data` bytes this process has not read
- **THEN** those bytes are written to stdout or the record file, and the process exits `0`

#### Scenario: Escape exit finishes the delivery

- **WHEN** the user types `Ctrl-A Ctrl-C` and the daemon has already issued bytes for this attachment
- **THEN** those bytes are delivered before the process exits `0` with the terminal restored

### Requirement: An announcement a daemon cannot honour still ends the attachment

When the daemon answers the announcement with `invalid-request`, attach SHALL end
without waiting for the bound, having delivered what it read, and exit `0`. When
the daemon neither closes nor answers within the bounded wait after the
announcement, attach SHALL end the same way instead of waiting without a bound.

#### Scenario: A daemon that refuses the announcement

- **WHEN** the daemon answers `channel.inputEnd` with `invalid-request` and does not close
- **THEN** attach ends without waiting for the bound, having delivered what it had read, and exits `0`

#### Scenario: A daemon that never closes still ends the attachment

- **WHEN** the daemon neither closes the connection nor answers within the bounded wait after the announcement
- **THEN** attach ends, having delivered what it had read, and exits `0` instead of waiting without a bound

### Requirement: A bound that expires inside a message is a failure

A bounded wait that expires between two messages ends the attachment as the
requirement above states. A bounded wait that expires after part of a message
has been read has seen a daemon break mid-frame, so attach SHALL fail as
`ipc-unavailable` rather than report a clean end with a dropped notification.

#### Scenario: The bound expires mid-message

- **WHEN** the bounded wait expires while a notification has been partly read
- **THEN** attach fails as `ipc-unavailable` and does not exit `0` as though the daemon had ended cleanly

### Requirement: A connection that ends without announcing delivers nothing

An attachment connection that ends without the end-of-input announcement SHALL
have its subscription removed, and SHALL receive nothing further, so a client
that dies mid-attachment leaves nothing behind.

#### Scenario: A client that dies without announcing

- **WHEN** an attached client's connection closes without having announced end of input
- **THEN** the daemon removes that attachment's subscription, delivers nothing further, and continues serving its other clients and the capture

### Requirement: Omitted channels selects automatic download lending

An omitted IPC `channels` SHALL select automatic download mode, independent of holder or
presence of target. The daemon SHALL resolve the target's optional channel from the request's
document. Explicit nonempty channels SHALL remain direct group mode. Both modes SHALL require
a valid package and resolved document; cold requests SHALL wait for enumeration cache fill
without their own read. Document/target failure SHALL close no handle and grant no lease.

#### Scenario: The daemon selects the UART

- **WHEN** channels is omitted and the selected target declares a local alias for serial:2
- **THEN** automatic mode borrows only serial:2 using that document's baud rate after offline/conflict preflight

#### Scenario: A no-UART target needs no bridge

- **WHEN** channels is omitted and the target omits channel, with an enumerated control-port board but no CH344
- **THEN** lend may succeed with channels empty, closes no UART and performs no bridge/offline preflight

#### Scenario: Explicit empty and null are not automatic mode

- **WHEN** the request explicitly supplies channels as [] or null
- **THEN** it fails invalid-request, closes no handle and reserves no board

#### Scenario: Holder does not choose mode

- **WHEN** an explicit nonempty group uses holder download, or omitted channels uses another nonempty holder
- **THEN** the array form, not holder text, decides direct group versus automatic download mode

#### Scenario: A cold lend performs no package read

- **WHEN** lend arrives before enumeration's package fill has completed
- **THEN** it waits boundedly for that fill and performs no own fs.get or warm-up

### Requirement: Download ownership is independent of optional UART borrowing

Every automatic download lease SHALL reserve its selected hw_id against another automatic
download until release or connection cleanup, with or without a UART. Existing token/owner,
idempotent/stale release, disconnect/abort/shutdown cleanup and restart rules SHALL apply.
Direct groups SHALL keep per-channel conflicts and offline allowance. A no-UART lease SHALL
NOT interrupt ordinary UART capture. Failed acquisition SHALL leave no download reservation.

#### Scenario: A second download of one board is refused

- **WHEN** one automatic download holds the board and another requests it, including the same owner or another target/channel
- **THEN** the second fails channel-lent and receives no token

#### Scenario: Distinct boards are independent

- **WHEN** a no-UART download holds one board and another selects a different valid board
- **THEN** the first board's download ownership alone does not refuse the second

#### Scenario: No-UART download does not lend ordinary channels

- **WHEN** a no-UART download holds its board while ordinary UART channels are capturing
- **THEN** no channel becomes lent, capture continues and direct groups retain their own channel-conflict rules

#### Scenario: Board-only explicit release is idempotent

- **WHEN** the owner releases a no-UART token and repeats that release
- **THEN** both return lease and empty channels, and the completed token cannot release a newer board lease

#### Scenario: A wrong owner cannot release a board-only lease

- **WHEN** another connection releases the no-UART token
- **THEN** it fails channel-lent and the owner's download reservation remains active

#### Scenario: Board-only connection cleanup

- **WHEN** the no-UART owner disconnects, fails or its connection task is aborted
- **THEN** the existing cleanup path releases its board reservation without a timer or UART reopen

#### Scenario: Failure does not leak download ownership

- **WHEN** automatic acquisition fails document/target/offline/close preflight before a lease is granted
- **THEN** it publishes no token or partial group and a later valid request is not blocked by a leaked board reservation

#### Scenario: Hardware replug does not transfer ownership

- **WHEN** a held no-UART board disappears and returns before release
- **THEN** the reservation stays with its hw_id until owner release/cleanup and is never transferred to a different board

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

A channel SHALL take the serial settings, the alias and the ring capacity of any other channel from the product document.

#### Scenario: Product default applies

- **WHEN** the cached manifest declares 921600 baud for `swd:0`
- **THEN** `swd:0` opens at bind time at 921600 with its other fields at their built-in defaults

#### Scenario: Other settings apply unchanged

- **WHEN** the resolved document's `swd:0` entry declares 7 data bits, even parity and 2 stop bits
- **THEN** `swd:0` opens with those values

### Requirement: Flow control and members a transport does not define are refused

A document whose entry declares a member its channel's transport does not define, or a flow control other than `none` for a UART the firmware drives, SHALL fail validation as `config-invalid` naming the document and the member. A UART the firmware drives is one whose endpoint is `control`, or `usb` on the `board` device: it is an instance of the firmware's `uart` peripheral, which has no handshake lines.

#### Scenario: Flow control is refused in a product document

- **WHEN** a product document's entry for `swd:0` declares `flow_control` `software` or `hardware`
- **THEN** the document fails validation as `config-invalid` naming the document and flow control

#### Scenario: Flow control is accepted on a bridge UART

- **WHEN** a product document's entry for `serial:0`, whose endpoint is `usb` on the `attached` CH344 device, declares `flow_control` `hardware`
- **THEN** the document validates and the setting is applied through the OS port, as before this change

#### Scenario: Flow control is refused on a board carrier

- **WHEN** a product document declares a `board` carrier for `serial:4` and its `channels` entry for `serial:4` declares `flow_control` `hardware`
- **THEN** the document fails validation as `config-invalid` naming the document, `serial:4` and flow control, without a board attached

#### Scenario: Invalid cached package falls back to built-in defaults

- **WHEN** the cached manifest's `swd:0` entry declares `flow_control` `software`
- **THEN** the package fails validation, the board binds with the built-in defaults, and a document-dependent command fails as `config-invalid` naming the package path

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

### Requirement: Attachment lease lifecycle notification shape

The daemon SHALL send id-less `channel.lease` notifications with exactly `dut`, canonical `channel`, and `phase`, plus `holder` only when `phase` is `lent`. The phases SHALL be `lent`, `released`, and `resumed`. No lease token, timestamp, port, or byte payload SHALL be included. This notification SHALL retain IPC protocol `1` and the same-build daemon/CLI deployment boundary.

#### Scenario: A committed lease is announced

- **WHEN** every close is acknowledged and a UART lease commits while an attachment remains subscribed
- **THEN** the daemon sends that attachment `channel.lease` with parameters equivalent to `{"dut":"front-lock","channel":"serial:0","phase":"lent","holder":"download"}` for that channel and holder

#### Scenario: Explicit release is announced once

- **WHEN** the owner releases that committed UART lease
- **THEN** the daemon sends the affected live attachments `phase: released` with only `dut`, `channel`, and `phase`, and replaying the completed release does not send a second notice

#### Scenario: Owner disconnect releases the channel

- **WHEN** owner EOF, connection failure, or abort cleanup ends a committed UART lease
- **THEN** affected live attachments receive the same `released` notice and use the same recovery behavior as explicit release

#### Scenario: A no-UART lease has no attachment notice

- **WHEN** an automatic lease borrows no channel
- **THEN** ordinary attachments continue without a lease pause or lifecycle notification

### Requirement: Attachment input refusal notification shape

The daemon SHALL send an id-less `channel.inputRefused` notification with exactly `dut`
and canonical `channel`, never as a structured error. It SHALL carry no error kind,
message, byte payload, timestamp, token, or port. At most one refusal notification SHALL
be queued per continuous pause, reset only when the pause ends. This notification SHALL
retain IPC protocol `1` and the same-build deployment boundary.

#### Scenario: Refusal while reserved or lent

- **WHEN** an attached client sends `channel.input` while its channel is reserved or lent
- **THEN** the daemon writes nothing and sends `channel.inputRefused` with parameters equivalent to `{"dut":"front-lock","channel":"serial:0"}` for that attachment

#### Scenario: Refusal while recovering

- **WHEN** an attached client sends `channel.input` after the lease ended while the same board has not returned to capturing
- **THEN** the daemon writes nothing and sends the same id-less notification rather than a `channel-offline` error

#### Scenario: A malformed refusal is rejected

- **WHEN** a line carries `channel.inputRefused` with a missing or malformed member
- **THEN** the client rejects the line as unreadable instead of starting or continuing a pause

#### Scenario: Refusals within one pause are not repeated

- **WHEN** the user sends several inputs during one uninterrupted reservation, lease, or recovery
- **THEN** the daemon queues at most one `channel.inputRefused` for that pause, and a later pause after recovery can queue its own first refusal

### Requirement: Attachment lease delivery is ordered and bounded

Each live attachment SHALL receive lifecycle notices, input refusals, and captured data in channel order: pre-reservation data before `lent`, `released` before `resumed`, and `resumed` before recovery data. Notices SHALL consume bounded delivery capacity rather than accumulating without limit. Exceeding the fixed delivery bound SHALL terminate only the slow attachment as `channel-client-too-slow`.

#### Scenario: A full normal lease cycle

- **WHEN** bytes were already queued before reservation and new bytes arrive after successful recovery
- **THEN** the attachment receives those earlier bytes, `lent`, `released`, `resumed`, and the recovery bytes in that order without a duplicate, a discarded pre-reservation byte, or invented lease-window bytes

#### Scenario: Repeated leases without data

- **WHEN** a client stops consuming notices while repeated leases commit and end on an otherwise quiet channel
- **THEN** lifecycle delivery remains bounded, the slow client eventually closes as `channel-client-too-slow`, and other attachments and lease owners continue independently

### Requirement: Lease end and capture recovery are separate attachment events

`released` SHALL mean ownership ended, not that capture succeeded. A waiting attachment SHALL receive `resumed` once only after its same-board channel actually returns to `capturing`. Failed or pending opens SHALL leave it waiting without a false recovery notice. A later lease SHALL supersede an unfinished recovery; unrelated cold opens or offline recovery SHALL NOT produce lease notices.

#### Scenario: Recovery takes several attempts

- **WHEN** release succeeds but the port fails to open and later succeeds through automatic retry
- **THEN** the attachment receives `released` when the lease ends, remains connected through the failed attempts, and receives one `resumed` only when capture actually succeeds

#### Scenario: Another lease arrives before recovery

- **WHEN** a direct lease commits on the same channel after release but before the previous recovery succeeds
- **THEN** the attachment observes the later `lent` and `released`, no superseded open announces recovery, and the next valid same-board capture produces one `resumed` for the latest completed lease

#### Scenario: A new attachment starts after release

- **WHEN** a new attachment is accepted while the channel is offline after an earlier lease ended
- **THEN** it follows ordinary offline attachment behavior and receives no retrospective lifecycle notices for a lease it did not observe

#### Scenario: Replacement hardware ends the old attachment

- **WHEN** the original lifecycle is replaced by a different `hw_id` after its last reservation and lease end
- **THEN** the old attachment ends as `channel-offline`, receives no false `resumed`, and neither its input nor its history transfers to the replacement board

#### Scenario: Shutdown is not recovery

- **WHEN** lease owner cleanup runs while the daemon is stopping
- **THEN** no port is reopened and no `resumed` is sent; attachment termination follows the existing daemon shutdown path

### Requirement: Attachment lease progress has local UTC timestamps

The CLI SHALL render one English stderr line for each received lease lifecycle notice, prefixed by an RFC 3339 UTC timestamp at second resolution and one space. The timestamp SHALL represent CLI rendering time, not daemon event time. Lending SHALL name the holder and explain waiting and escape detach; release SHALL explain pending automatic recovery; resumed SHALL confirm actual capture.

#### Scenario: Three lifecycle progress lines

- **WHEN** an attachment observes a normal lease cycle
- **THEN** stderr contains timestamp-prefixed messages equivalent to `serial:0 lent to download; waiting for the lease to end (Ctrl-A Ctrl-C detaches)`, `serial:0 lease ended; waiting for capture to resume automatically`, and `serial:0 capture resumed`, in that order

#### Scenario: Timestamp syntax and payload separation

- **WHEN** a lifecycle notice is rendered in raw or JSON output mode
- **THEN** its line starts with a timestamp such as `2026-11-09T08:12:31Z `, and neither the timestamp nor the message is written to stdout or the record file

#### Scenario: Holder text cannot forge additional lines

- **WHEN** the holder contains a newline or terminal control characters
- **THEN** the CLI escapes those characters in its single progress line instead of emitting forged lines or terminal control sequences

### Requirement: Paused input refusal is a notification, not a terminal error

In an established attachment, refused input SHALL arrive as a `channel.inputRefused`
notification and SHALL be nonterminal, including during reservation before the lending
notice and during post-lease recovery. A structured error on an established attachment
SHALL remain terminal. Refused bytes SHALL NOT be retained or retried. The CLI SHALL warn
with the same UTC timestamp prefix at most once per continuous pause and resume normal
input after recovery.

#### Scenario: Input during reservation or lending

- **WHEN** the user types while an established attachment's channel is reserved or lent
- **THEN** the daemon sends `channel.inputRefused`, a timestamped stderr warning explains that input was not sent and will not be replayed, and the CLI continues waiting instead of exiting

#### Scenario: Input after release but before recovery

- **WHEN** the user types after the lease ends while the same channel is still offline recovering
- **THEN** the daemon sends `channel.inputRefused`, the CLI remains connected, sends no delayed write, and does not repeatedly warn within that same pause

#### Scenario: Input refusal is ordered with its context

- **WHEN** an input refusal occurs while lifecycle notices or earlier data for that pause are still pending delivery
- **THEN** the refusal arrives in channel order and remains usable even if the user typed before seeing the notice

#### Scenario: Input works after recovery

- **WHEN** capture resumes and the user types fresh bytes
- **THEN** fresh input reaches the channel with existing raw-byte semantics, no previously refused bytes are sent, and a later pause can produce its own first warning

#### Scenario: Escape or EOF during a pause

- **WHEN** the user types `Ctrl-A Ctrl-C` or stdin reaches EOF while waiting through reservation, lending, or recovery
- **THEN** the existing input-end announcement and bounded drain end the attachment without waiting for the lease, with terminal restoration and exit status `0` after a successful restore

#### Scenario: A terminal error during a pause still fails

- **WHEN** an established attachment receives a structured error while waiting, including malformed daemon data, a slow-client close, an ended binding, or a worker write failure
- **THEN** the CLI prints the existing structured failure to stderr and exits non-zero instead of treating every error as a reason to wait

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

### Requirement: A description the daemon cannot trust is refused

The daemon SHALL validate a board's description before it decides any port. A description
that breaks a rule SHALL fail the attribution as `channel-attribution-ambiguous`, naming
the offending declaration, and the daemon SHALL open no port for that board.

#### Scenario: A description is validated before a port is chosen

- **WHEN** a board answers a description request
- **THEN** the daemon validates every declaration before it selects any port

### Requirement: A description's declarations are validated

A locator SHALL be spelled as `control-link` defines and SHALL appear once. A `board`-device
endpoint's interface SHALL NOT be the board's control interface. An `attached`
endpoint's vendor and product id SHALL be non-zero and SHALL NOT be the board's own. An
`attached` endpoint for a device with more than one port SHALL name an interface. A serial
SHALL be printable ASCII. A declared transport SHALL be one this daemon implements. The
board identifier SHALL be non-empty printable text.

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

- **WHEN** a board's description declares `serial:0` twice or two of its declarations name one control stream
- **THEN** attribution fails as `channel-attribution-ambiguous` naming the duplicated locator or the shared stream

#### Scenario: A transport the daemon does not implement

- **WHEN** a board's description declares the transport `i2c`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that channel and transport, and no port or stream is opened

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

When the board description is unknown, a channel command SHALL wait a bounded
time. No answer in time or a non-description SHALL fail as
`channel-attribution-ambiguous`. `unsupported-method` SHALL say channel
description is unsupported and firmware needs upgrading; other failures SHALL
say the description could not be obtained and advise checking the connection or
board state. Multiple enumerated HAND boards SHALL fail as
`channel-attribution-ambiguous` without querying any board.

#### Scenario: The first command waits and succeeds

- **WHEN** a channel command runs right after a board was plugged in
- **THEN** it waits for the board's description and binds the channels the board declares

#### Scenario: A board that never answers

- **WHEN** the board does not answer the description request within the bound
- **THEN** the command fails as `channel-attribution-ambiguous`, says the board description could not be obtained, and directs the user to check the connection or board state

#### Scenario: Two boards are refused without a read

- **WHEN** two distinct online HAND `hw_id`s are enumerated
- **THEN** the command fails as `channel-attribution-ambiguous` and no description request is sent

#### Scenario: Firmware does not implement channel description

- **WHEN** the board answers `board.describe` with `unsupported-method`
- **THEN** the command fails as `channel-attribution-ambiguous`, explains that the firmware does not support channel description, and directs the user to upgrade the firmware

#### Scenario: Another answer is not a description

- **WHEN** the board answers the description request without a description and without `unsupported-method`
- **THEN** the command fails as `channel-attribution-ambiguous`, says the board description could not be obtained, and directs the user to check the connection or board state rather than presenting it as evidence of old firmware

### Requirement: The product document may overlay carriers

The daemon SHALL merge the `attached`-device entries of the bound board's cached manifest's
`carriers` member over the board's description, and SHALL recompute the result for every
binding attempt. An entry for a channel the board does not declare SHALL add that channel
as a `usb` declaration with an `attached` endpoint carrying a vendor id, a product id and
an interface number. A board that publishes no valid package SHALL have no overlay.

#### Scenario: An overlay adds a carrier

- **WHEN** a board's description declares no `attached`-device channel and its cached manifest declares one for `serial:0`
- **THEN** `serial:0` is bound to the declared device when exactly one enumerated port carries it

#### Scenario: A board without a package has no overlay

- **WHEN** a board publishes no package, or a package that failed validation
- **THEN** the channels declared for it are its description's

### Requirement: The daemon merges only `attached` entries

The daemon SHALL NOT merge a `board`-device entry: the board applies those itself, and the
daemon learns the result only from the description.

#### Scenario: A board-device carrier is the board's to apply

- **WHEN** a board's cached manifest declares a `board`-device carrier for `serial:4`
- **THEN** the daemon adds no channel from that entry and binds `serial:4` only when the board's description declares it

### Requirement: An overlay cannot change the baseline

An overlay entry for a channel the board's description already declares SHALL add only a
serial number. An entry SHALL NOT change the vendor id, product id or interface number of
a declaration the board makes, SHALL NOT remove a declaration and SHALL NOT declare a
`board`-device channel. An entry that breaks one of these rules SHALL fail as
`config-invalid` naming the document.

#### Scenario: An overlay adds a serial number

- **WHEN** a board's description declares `serial:0` on a bridge interface without a serial and its cached manifest declares a serial for `serial:0`
- **THEN** the device whose reported serial equals the declared serial after ASCII upper-casing is the one that binds

#### Scenario: An overlay cannot re-point a baseline channel

- **WHEN** the cached manifest declares a vendor id, product id or interface number for `serial:0` that differs from the description's
- **THEN** the command fails as `config-invalid` naming the document

#### Scenario: An overlay cannot declare the board's own interface

- **WHEN** the cached manifest's carriers declare, as an `attached` entry, a channel the board's description declares on its own device
- **THEN** the command fails as `config-invalid` naming the document

### Requirement: A published overlay takes effect on the next binding attempt

A `device.provision` whose read-back agrees SHALL replace the board's cached package, and
the next binding attempt SHALL use the `carriers` of the replaced package. The daemon SHALL
NOT require a restart, a replug or a new session for an overlay to take effect.

#### Scenario: Publishing an overlay re-binds

- **WHEN** a package whose manifest declares a carrier for a channel the bound board's baseline lacks is published and its read-back agrees
- **THEN** the next binding attempt binds that channel to the declared device

#### Scenario: Removing an overlay restores the baseline

- **WHEN** a package whose manifest declares no carrier is published to a board that was bound through an overlay
- **THEN** the next binding attempt binds the baseline's channels only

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

### Requirement: A refused carrier is reported

When the bound board's description lists a refusal for a channel the resolved or
cached document declares, a command that needs that document SHALL fail as
`config-invalid` naming the document, the channel and the board's reason, with
guidance to correct the carrier or resource conflict, republish the corrected
package and restart the board. `channel ls` and `channel read` SHALL NOT fail:
they list the board's declared channels and say nothing about the refusal.

#### Scenario: A refused carrier blocks a download

- **WHEN** the board refused the package's carrier for `serial:4` and the selected download target names `serial:4`
- **THEN** the command fails as `config-invalid` naming the document, `serial:4` and the board's reason, and no programmer runs

#### Scenario: Listing is unaffected

- **WHEN** the board refused the package's carrier for `serial:4` and `hand channel ls` runs
- **THEN** the table lists the board's declared channels, `serial:4` is absent, and no warning is printed

#### Scenario: A post-restart refusal includes the next action

- **WHEN** setup confirmed the package, the board restarted, and a document-dependent command encounters a carrier the firmware refused
- **THEN** its existing `config-invalid` error names the refused channel and firmware reason and tells the user to correct the carrier or resource conflict, republish the corrected package and restart the board, without treating package publication as proof the carrier is usable

### Requirement: A board carrier's settings are judged at load

A product document whose `carriers` declare a `board` peripheral for a channel
SHALL have that channel's `channels` entry judged at load, against the transport
the peripheral speaks: an entry declaring a member that transport does not
define, or a flow control other than `none` for a `uart` peripheral, SHALL fail
as `config-invalid` naming the document, the channel and the member, without a
board attached.

#### Scenario: A UART member on a non-UART entry

- **WHEN** a document's `carriers` declare a channel of a peripheral speaking `i2c` and its `channels` entry declares `baud_rate`
- **THEN** the document fails as `config-invalid` naming the document, the channel and the peripheral, because this firmware instantiates no such peripheral; the member is never judged

#### Scenario: Flow control on a board UART

- **WHEN** a document declares a `board` carrier with `peripheral` `uart` for `serial:4` and its `channels` entry for `serial:4` declares `flow_control` `hardware`
- **THEN** the document fails as `config-invalid` naming the document, `serial:4` and flow control, without a board attached

### Requirement: A call's exchange reserves the REPL channel

While a call's or a warm-up's REPL exchange runs for a board, the daemon SHALL
hold that board's `repl:0` as a daemon-internal reservation of that exchange
and refuse new user input on it: attachments keep their settled paused-input
notice, and `channel send` fails without queueing any delayed write. The
reservation ends when the exchange ends.

#### Scenario: Attachment input during an exchange

- **WHEN** an attached client sends input while a call's exchange runs on `repl:0`
- **THEN** the daemon writes nothing and sends `channel.inputRefused`, at most once for that exchange, and fresh input reaches the channel once the exchange has ended

#### Scenario: Send during an exchange

- **WHEN** `hand channel send repl:0 "print(1)"` runs while a warm-up's exchange runs on that channel
- **THEN** it fails as `channel-lent` naming the exchange in progress, queues no delayed write and performs no worker write

#### Scenario: Attach during an exchange

- **WHEN** a client attaches to `repl:0` while a call's exchange runs
- **THEN** the attach succeeds at once, delivers any requested replay, and receives the exchange's REPL output as it is captured

#### Scenario: The exchange is never blocked by an attachment

- **WHEN** a call starts while any number of clients are attached to `repl:0`, and one of them stops reading
- **THEN** the exchange runs within its budget, refusing new input while it lasts, and the slow attachment follows the existing delivery-bound rule

#### Scenario: The reservation is not a lease

- **WHEN** a call's exchange runs on `repl:0` while a client is attached
- **THEN** the attachment receives no `channel.lease` notification, `hand channel ls` still reports the channel `capturing`, and the reservation leaves no lease behind when the exchange ends

### Requirement: An entry for the REPL channel is refused

A product document's `channels` entry or alias naming `repl:0` SHALL fail that
document's validation as `config-invalid` naming the document and the channel,
whatever members the entry carries, judged before its members are judged
against the transport.

#### Scenario: A manifest entry for the REPL channel

- **WHEN** a board's cached manifest declares a `channels` entry for `repl:0`
- **THEN** the package fails validation as `config-invalid` naming the package and `repl:0`, the board binds with every channel at the built-in defaults, and a command that needs the document fails naming the package path

#### Scenario: Setup refuses an entry for the REPL channel

- **WHEN** `hand device setup --from` names a document whose `channels` declare `repl:0`
- **THEN** the setup fails as `config-invalid` naming the file and `repl:0`, nothing is published, and the device keeps its previously published package

#### Scenario: An alias for the REPL channel

- **WHEN** a document gives `repl:0` an alias
- **THEN** the document fails as `config-invalid` naming the document and `repl:0`, and the channel answers only under its canonical locator

#### Scenario: The REPL channel always opens at the defaults

- **WHEN** a board with a valid package binds
- **THEN** `repl:0` opens with the transport's built-in settings, and no `stream.configure` is sent for it at bind time or after

### Requirement: Channel throughput window

The daemon SHALL keep, per channel and per direction, a rolling window of the bytes that
channel moved, three seconds wide, divided into 30 buckets of 100 ms, so its memory stays
constant whatever the byte or event rate. The width SHALL be a constant of the daemon: no
flag, IPC parameter, configuration file or document setting SHALL change it.

#### Scenario: Memory stays constant

- **WHEN** a channel moves bytes at any rate, for any duration
- **THEN** its window keeps 30 buckets per direction and grows with neither the byte count nor the number of events

#### Scenario: No setting changes the width

- **WHEN** a flag, an IPC parameter, a configuration file or a product document names a window width
- **THEN** the window stays three seconds wide

### Requirement: The rate of a capturing channel

A `capturing` row SHALL report `tx_bytes_per_sec` and `rx_bytes_per_sec` as integers: the
floor of the bytes inside the window divided by the window's three-second width, in bytes
per second. The divisor SHALL be the window width alone; a rate SHALL NOT be scaled by how
long the port has been open.

#### Scenario: Bytes inside the window

- **WHEN** a capturing channel received N bytes and wrote M bytes inside the window
- **THEN** its row reports `rx_bytes_per_sec` as the floor of N divided by 3 and `tx_bytes_per_sec` as the floor of M divided by 3

#### Scenario: Bytes older than the window

- **WHEN** every byte a capturing channel moved is older than the window
- **THEN** both of its members are `0`

#### Scenario: A rate is not scaled by the port's age

- **WHEN** a channel has been capturing for an hour and moved N bytes inside the window
- **THEN** its rate is the floor of N divided by 3, not an average over the hour

### Requirement: A bucket at the trailing edge expires whole

A bucket SHALL count only while its start instant is at or after the answer's instant minus
the window width; a byte in an older bucket SHALL never count. A rate therefore omits up to
one bucket width of bytes still inside the window and never includes a byte older than the
window.

#### Scenario: The bucket at the edge counts

- **WHEN** a bucket's start instant is exactly the answer's instant minus the window width
- **THEN** the bytes of that bucket count

#### Scenario: The bucket before the edge does not

- **WHEN** a bucket's start instant is earlier than the answer's instant minus the window width
- **THEN** none of its bytes count, whatever instants those bytes were recorded at

### Requirement: Each byte counts at the instant its I/O boundary observed it

The instant a byte counts at SHALL be the instant its I/O boundary observed it - the
worker's read, the arrival of a control-link stream frame, the return of a successful write
- and SHALL travel with the event, so a later application of that event SHALL NOT move the
byte into or out of the window.

#### Scenario: A lagging application keeps the read's instant

- **WHEN** the daemon applies a read later than the instant the port returned its bytes
- **THEN** those bytes count at the read's instant

#### Scenario: A write counts when it returns

- **WHEN** a write to a capturing channel succeeds
- **THEN** its bytes count at the instant the write returned

### Requirement: Received bytes count once, at the capture boundary

Every byte a channel captures SHALL count towards `rx_bytes_per_sec` exactly once, at the
single point where captured bytes enter the channel, which serves serial ports and
control-link streams alike. Counting SHALL NOT depend on the capture ring: bytes the ring
has already evicted SHALL still count.

#### Scenario: A control-link stream counts like a port

- **WHEN** a control-link stream channel receives a frame
- **THEN** its bytes count towards that channel's `rx_bytes_per_sec` as a serial port's bytes do

#### Scenario: Evicted bytes still count

- **WHEN** a channel's capture ring has evicted bytes that arrived inside the window
- **THEN** those bytes still count towards that channel's rate

### Requirement: Written bytes count on success

A channel's `tx_bytes_per_sec` SHALL count every successful write exactly once, by the
count the write reports: the count a serial write returns, or the count the board accepts
for a control-link stream write, which may be smaller than the request. A `channel send`, an
attachment's input and a REPL exchange's write on `repl:0` all count, each at the instant
its write returned. A failed write SHALL count nothing. The line ending `channel send`
appends is on the wire and counts.

#### Scenario: A text write counts its line ending

- **WHEN** `channel send serial:0 "AT"` succeeds with the default line ending
- **THEN** three bytes count towards that channel's `tx_bytes_per_sec`

#### Scenario: A partial stream write counts what the board accepted

- **WHEN** the board accepts one byte of a three-byte write to a control-link stream channel
- **THEN** one byte counts towards that channel's `tx_bytes_per_sec` and the two unaccepted bytes do not

#### Scenario: A failed write counts nothing

- **WHEN** a write to a channel fails
- **THEN** no byte counts towards that channel's `tx_bytes_per_sec`

#### Scenario: A REPL exchange's write counts

- **WHEN** a REPL exchange writes on `repl:0` and the board accepts N bytes
- **THEN** N bytes count towards `repl:0`'s `tx_bytes_per_sec`

#### Scenario: A write counts once, into the session that wrote it

- **WHEN** a `channel send`, an attachment's input or a REPL exchange's write succeeds on a capturing channel
- **THEN** the count it reported is added once to that channel's `tx_bytes_per_sec`, and a write that returns after its channel stopped capturing or started a new open attempt adds nothing

### Requirement: A rate never spans two port sessions

The window SHALL be cleared whenever a channel stops being `capturing` - a close, a lend,
an offline transition or a replaced binding - and whenever a new open attempt starts on a
channel that never left `capturing`, so a channel that starts capturing again counts from
zero. A rate SHALL NOT mix two port sessions and SHALL NOT span an interval the daemon did
not observe.

#### Scenario: A channel that captures again counts from zero

- **WHEN** a channel stops capturing and later starts capturing again
- **THEN** the bytes of its earlier session no longer count towards its rate

#### Scenario: A lent interval is not observed

- **WHEN** a channel is lent and later recovers its port
- **THEN** the rate it reports after recovery counts only the bytes of the recovered session

#### Scenario: A stream channel that reopens in place

- **WHEN** a control-link stream channel that never left `capturing` starts a new open attempt
- **THEN** its window is empty when that attempt starts, and its rate counts only the bytes captured since

#### Scenario: Frames between a failed open and the next attempt

- **WHEN** an open attempt on a channel fails and frames arrive before the next attempt starts
- **THEN** those frames count towards no rate of that channel

### Requirement: Rows without a rate

A `lent` or `offline` row SHALL report no rate: both JSON members SHALL be `null` and the
table SHALL print `N/A` in the `TX` and `RX` columns, because the daemon observed nothing of
a port it does not hold.

#### Scenario: A lent row reports no rate

- **WHEN** `hand channel ls` lists a lent channel
- **THEN** its row prints `N/A` in both columns and carries both members as `null` in JSON

#### Scenario: An offline row reports no rate

- **WHEN** `hand channel ls` lists an offline channel
- **THEN** its row prints `N/A` in both columns and carries both members as `null` in JSON

### Requirement: The rate members are optional on the wire

`tx_bytes_per_sec` and `rx_bytes_per_sec` SHALL be optional members of a `channel.list`
row. A row that carries neither SHALL read as absent, SHALL render as `N/A` in both table
columns and `null` in JSON, and the command SHALL still exit `0`.

#### Scenario: A row without the members

- **WHEN** `channel.list` answers a row that carries neither member
- **THEN** `hand channel ls` prints `N/A` in both columns, `--json` prints both members as `null`, and the command exits `0`

#### Scenario: A row that carries both members

- **WHEN** `channel.list` answers a row that carries both members
- **THEN** the CLI renders those values unchanged

### Requirement: The table prints rates with binary units

The `TX` and `RX` columns SHALL print a rate human readably, in `B/s`, `KiB/s` or `MiB/s`
according to its magnitude, and SHALL print `N/A` where the row carries no rate.

#### Scenario: A rate prints with its unit

- **WHEN** a capturing row reports a rate
- **THEN** its `TX` and `RX` cells print the number with the `B/s`, `KiB/s` or `MiB/s` unit that fits it

### Requirement: Throughput is the same on every host

The window and the rates it yields SHALL behave identically on Windows and on Linux/macOS,
with no platform-specific path.

#### Scenario: The same bytes give the same rate

- **WHEN** the same bytes move inside the same window on Windows and on Linux/macOS
- **THEN** both hosts report the same rates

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
