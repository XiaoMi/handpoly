# Spec Delta

## MODIFIED Requirements

### Requirement: Canonical channels and aliases

Every bound board SHALL expose `serial:0` through `serial:3`. The cached manifest MAY give
an ordinary channel command an alias and serial settings in its entry for that channel.
A lease SHALL instead resolve aliases and its effective baud rate from the document the
request's resolution selects. Uniqueness SHALL be judged within that document alone, only
its alias SHALL resolve in that context, and a spelling of the form `serial:<digits>` SHALL
be reserved and rejected. No per-DUT host binding or override file SHALL contribute values.

#### Scenario: Unconfigured board

- **WHEN** a board with no valid package is bound
- **THEN** all four canonical channels are available with default serial settings and buffer capacities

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

### Requirement: Invalid configuration never blocks a command

The channel settings a board's channels open with at bind time SHALL come from the cached
package's manifest, because binding is the daemon's own action and consults no working
directory. A lease SHALL lend at the baud rate of the document the requesting command's
resolution selects. A board whose package failed validation SHALL still bind its channels:
`ls`, `read`, `attach` and `send` SHALL answer with the built-in defaults, and the failure
SHALL be reported to the command that needs the document (`call`, `download`, a lease), not
to the channel commands.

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

#### Scenario: Warning after recovery

- **WHEN** the failure is fixed by a publish and a later request follows
- **THEN** the board rebinds with the new package's settings, and that request resolves the new document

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

When a board is bound, `hand channel ls [--device <DEVICE>] [--json]` SHALL report four rows
in locator order with `dut`, `channel`, `alias`, `transport`, and `state`. The table headers
SHALL be `DUT`, `CHANNEL`, `ALIAS`, `TRANSPORT`, and `STATE`. `dut` SHALL be the package's
`model` when the board publishes a valid package, else its `hw_id`. No `warning` member
SHALL be emitted, because the command reads no document.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object whose sole member is a `channels` array, aliases use `null` when
  absent, transport is `serial`, and rows run from `serial:0` to `serial:3`

#### Scenario: Configuration warning in text mode

- **WHEN** the bound board's resolution fails and `hand channel ls` runs without `--json`
- **THEN** stderr carries no warning and stdout carries only the table, because the list reads no document

#### Scenario: Configuration warning in JSON mode

- **WHEN** the bound board's resolution fails and `hand channel ls --json` runs
- **THEN** the object has no `warning` member and `channels` lists the four rows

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

### Requirement: Single-board channel attribution

The daemon SHALL bind channels only for exactly one distinct online HAND `hw_id`, after
repeated control-interface reports collapse, and one complete CH344 `1a86:55d5` interface
set. The MCU `hw_id` SHALL identify the board; CH344 serials SHALL be diagnostic only.
A valid cached manifest's `model` SHALL supply the displayed `dut`, otherwise `hw_id` SHALL.

#### Scenario: One board and one complete bridge

- **WHEN** one online HAND control interface reports `hw_id` `05B8FFD649769855` and CH344 interfaces `0`, `2`, `4`, and `6` are present exactly once
- **THEN** the daemon binds four channels to that `hw_id`, regardless of the CH344 serial value

#### Scenario: Configured board alias

- **WHEN** the uniquely bound board's valid cached package declares `model` `front-lock`
- **THEN** its channels carry `dut` `front-lock` while retaining the same `hw_id`, without consulting a host binding

### Requirement: Ambiguous attribution is refused

A new attribution attempt with fewer than four required CH344 ports, distinct ports claiming
one required interface, missing interface metadata, an unexpected interface, or multiple
online HAND `hw_id`s SHALL fail as `channel-attribution-ambiguous`. The daemon SHALL NOT
open an ambiguous port or emit a partial result; `--device` SHALL NOT bypass attribution.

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

### Requirement: Atomic channel lease acquisition

`channel.lend` SHALL use omitted `channels` for automatic download mode and an explicit
nonempty array for direct group mode; empty/null SHALL be invalid-request. Required cwd
SHALL be absolute. The daemon SHALL resolve the document/target before closure or grant.
Both modes SHALL select only a currently enumerated control-port board by hw_id, or the
sole such board when the selector is omitted. A retained UART binding/lifecycle SHALL NOT
select an absent board for a new lend; an absent explicit hw_id or empty enumeration SHALL
fail as channel-not-found before package waiting, handle closure or grant. Direct groups'
offline-UART allowance SHALL require their board to remain enumerated.
Borrowed UART groups SHALL commit atomically after all closures are acknowledged.
Success SHALL return lease, hw_id, dut, canonical channels and resolved document; no-UART
automatic mode SHALL return an empty channels array under one board download lease.

#### Scenario: Successful group lend

- **WHEN** a valid request supplies its absolute `cwd`, optional board/target selectors,
  canonical names or aliases in `channels` and a nonempty `holder`
- **THEN** every resolved target is reserved without duplicates, handles close before success,
  and the result carries `lease`, `hw_id`, `dut`, canonical-channel-sorted `channels` with
  `channel`/`port`, and `document` with source, target, download facts, image base and entries

#### Scenario: Bound offline channel is lent

- **WHEN** a known bound channel is offline and a direct group lend has no conflict
- **THEN** group lending may succeed without opening it; this does not guarantee external
  opening and does not override download's separate offline-channel preflight

#### Scenario: Invalid group is rejected

- **WHEN** channels is explicitly empty/null, supplied aliases resolve to a duplicate,
  holder is empty, cwd is relative or required parameters are malformed
- **THEN** the daemon answers `invalid-request`, closes no handle and creates no lease

#### Scenario: Conflict rejects the whole group

- **WHEN** any requested channel is lent or reserved, including an identical owner retry
- **THEN** the whole request fails as `channel-lent`, issues no new token and lends no nonconflicting member

#### Scenario: Close acknowledgements gate commit

- **WHEN** one target has not acknowledged its handle closure
- **THEN** no success or partial group is published; unrelated operations continue and commit waits for every acknowledgement

#### Scenario: Close outcome is uncertain

- **WHEN** acquisition cannot obtain definitive closure acknowledgement for every target
- **THEN** it neither succeeds nor reopens affected ports; cancellation or lost acknowledgement alone authorizes no rollback

### Requirement: Lease during hardware changes

Hotplug and attribution changes SHALL NOT offline, reopen, resize, remap or retire a
reserved or lent UART before its acquisition resolves or its lease ends. A different
hw_id SHALL NOT inherit a pending/active lease or its ring. Existing lease release and
connection cleanup SHALL remain available through discovery/attribution/document errors.
Retaining an old lifecycle SHALL NOT authorize a new lend to its absent board; all new
lends SHALL use current control-port enumeration and the current per-session package.
The replacement UART lifecycle SHALL start with fresh rings only after the old
lifecycle's final lease/reservation has ended.

#### Scenario: Original hardware disappears and returns

- **WHEN** the original board or bridge disappears and later returns while a lease is active
- **THEN** its UART remains lent with its old ring/settings and release uses safe latest same-board attribution for recovery

#### Scenario: Different board appears during acquisition or a lease

- **WHEN** a singleton snapshot reports a different hw_id while a group is reserved or any lease is active
- **THEN** the old lifecycle retains reserved/lent ports, settings and rings, other channels become offline, and no lease or attachment transfers to the new board

#### Scenario: Release after replacement

- **WHEN** two direct groups were acquired on the old board before it departed and a different hw_id is now the singleton board
- **THEN** releasing the first keeps the other lease and old rings intact; releasing the final lease permits the replacement's fresh lifecycle without reusing old capture

#### Scenario: Release through global failures

- **WHEN** discovery, attribution or document resolution is failing while a lease is active
- **THEN** its owner can release and disconnect cleanup can proceed without opening an unsafe port

#### Scenario: Configuration changes during a lease

- **WHEN** cached serial settings or ring capacity change while a UART is lent
- **THEN** reconciliation defers those changes for that channel until release

#### Scenario: An absent retained board cannot receive a new lend

- **WHEN** an old UART lifecycle is retained for active leases but its board no longer enumerates and a new lend explicitly names its hw_id
- **THEN** either mode fails channel-not-found before package waiting, closes no handle and grants no token, while existing leases remain releasable

#### Scenario: An empty enumeration has no selection fallback

- **WHEN** no control-port board enumerates but a UART lifecycle is retained and a new lend omits its selector
- **THEN** it fails channel-not-found rather than selecting the retained lifecycle

## ADDED Requirements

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

## REMOVED Requirements

### Requirement: Channel settings are written by `channel set`

**Reason**: Channel settings belong to the product document; a per-bench file layer
duplicated them and could disagree with the published package.
**Migration**: Edit the `channels` entry in `.hand/plugin.json` and run `hand device setup`.

### Requirement: Channel settings gate on the target file

**Reason**: There is no file to gate on.
**Migration**: None.
