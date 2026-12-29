# Spec Delta

## MODIFIED Requirements

### Requirement: Configured and implicit discovery

Discovery SHALL include one entry per enumerated HAND board. A board whose cached package
validated uses its package's `model` as `dut` and reports `configured` true; any other board
forms an implicit DUT with `dut` equal to `hw_id` and `configured` false. No host file SHALL
contribute an entry, and a board that does not enumerate SHALL NOT be listed.

#### Scenario: Unconfigured board is connected

- **WHEN** board `05B8FFD649769855` enumerates and publishes no valid package
- **THEN** the list contains `{ "dut": "05B8FFD649769855", "hw_id": "05B8FFD649769855", "online": true, "configured": false }`

#### Scenario: Configured board is offline

- **WHEN** a board that published a package does not enumerate
- **THEN** the list does not contain it, because nothing on the host declares a board

#### Scenario: Configured online board is not duplicated

- **WHEN** a board's REPL and control interfaces enumerate and its cached package validated
- **THEN** one entry reconciles the package's `model` and the hardware identity, with no
  per-interface duplicates

### Requirement: Live board status

`hand device status [--device <DEVICE>] [--json]` SHALL report one live reading per
enumerated HAND board, each taken as one `ping` on the control session the daemon
holds for that board. `--device` SHALL select one board by enumerated `hw_id`. The
command SHALL sort the entries by `dut` then `hw_id` and derive its exit code from them.

#### Scenario: Status reaches the board through the daemon

- **WHEN** `hand device status` runs
- **THEN** it sends one `device.status` request, opening no control port itself, and starts a daemon when none answers

#### Scenario: A daemon that cannot be reached keeps its kind

- **WHEN** no daemon answers and none can be started
- **THEN** the command fails with the lifecycle kind that names why, such as `daemon-start-timeout` or `ipc-unavailable`, and stdout stays empty

#### Scenario: One reading per online board

- **WHEN** two HAND boards enumerate and the command runs without `--device`
- **THEN** its result holds both boards, each with one exchange performed against its own port

#### Scenario: One reading per online board

- **WHEN** the same two boards already have valid cached packages and another unfiltered status request runs
- **THEN** each board still receives a fresh ping rather than a cached status reading

#### Scenario: The DUT is selected

- **WHEN** the command runs with `--device` naming an enumerated `hw_id`
- **THEN** its result holds that one board, reported under its `model` or `hw_id`

#### Scenario: The named board is not connected

- **WHEN** `--device` names a board that does not enumerate
- **THEN** the command fails as `channel-not-found` and prints no result

#### Scenario: The selector matches nothing

- **WHEN** `--device` names no enumerated `hw_id`
- **THEN** the command fails as `channel-not-found` with a hint naming the 16-digit spelling, and prints no result

#### Scenario: Nothing is polled or cached

- **WHEN** the command runs twice with no change on the bench
- **THEN** each request performs its own `ping` on the session the daemon already holds, the report is not served from a stored reading, and nothing was polled in between

### Requirement: Live status entries

Every entry SHALL carry `dut`, `hw_id`, `online`, `configured` and `reachable`. When `reachable` is
true the entry SHALL also carry the board's `protocol`, `firmware`, `uptime` as an unsigned integer
count of milliseconds, and `mp_runtime` with its `heartbeat`; when it is false those four members
SHALL be absent and the entry SHALL carry an `error` string instead. `reachable` SHALL be true
exactly when a `ping` result arrived.

#### Scenario: A reachable board's entry

- **WHEN** a board answers `ping`
- **THEN** its entry carries `protocol` `0`, the board's `firmware`, its `hw_id`, its `uptime` and `mp_runtime.heartbeat`, and no `error`

#### Scenario: An unreachable board's entry

- **WHEN** an enumerated board's projected control port cannot be opened, or nothing answers within the budget
- **THEN** the entry carries `reachable` false and an `error` string, and omits `protocol`, `firmware`, `uptime` and `mp_runtime`

#### Scenario: An answering failure is not a reading

- **WHEN** the board answers `ping` with an error kind, such as firmware that does not implement it
- **THEN** the entry carries `reachable` false and an `error` naming that kind and message, because no result arrived

#### Scenario: A board with no port says so

- **WHEN** no control port enumerates for a board
- **THEN** that board contributes no status entry; an explicit selector naming it fails as
  `channel-not-found`, rather than producing a configured-but-offline ghost entry

#### Scenario: A silent board names its budget

- **WHEN** the port opens but nothing answers within the budget
- **THEN** its `error` names the 1000 ms budget

### Requirement: `device setup` settles the host rules first

`hand device setup [--from <FILE>] --device <HW_ID> [--json]` SHALL validate the hardware
ID, the source product document and its package before touching a board. `--device` SHALL
be exactly 16 uppercase hexadecimal digits and required; `--from` SHALL default to
`.hand/plugin.json` under the requesting CLI's working directory. No alias or host binding
SHALL be validated or installed.

#### Scenario: Hardware ID is malformed

- **WHEN** `--device` is short, lowercase, or not hexadecimal
- **THEN** the argument parser rejects the invocation before any file is read

#### Scenario: Explicit alias is malformed

- **WHEN** `--alias` is supplied, regardless of its value
- **THEN** the argument parser rejects the removed flag with exit `2`, without a publish

### Requirement: A failed setup writes nothing

Setup SHALL write no local binding, configuration directory or temporary binding file on
any path. A failure before publish SHALL leave the board's package unchanged. A board-side
publish or comparison failure SHALL keep its existing failure kind; no local write follows.

#### Scenario: Plugin does not resolve

- **WHEN** the product document named by `--from` cannot be read
- **THEN** setup fails before any daemon request, creates no configuration directory and leaves the board's package untouched

#### Scenario: Interrupted before completion

- **WHEN** the setup process is killed before completion
- **THEN** no binding or temporary binding file is left, because no local install is attempted

#### Scenario: A refused put leaves the binding as it was

- **WHEN** the board answers the put with an error
- **THEN** the command fails as `device-provision-failed`, and existing orphan host files remain untouched

### Requirement: A confirmed publish is never rolled back

After the daemon confirms matching read-back bytes, the board SHALL keep that package.
There SHALL be no local binding-write step whose failure could turn a confirmed publish
into a configuration failure or trigger a rollback.

#### Scenario: The host write fails after the board confirmed

- **WHEN** bytes were published and read back identical while the old host identity directory is unwritable
- **THEN** setup still succeeds without writing there, and the board keeps the confirmed package

### Requirement: Setup output

With `--json`, setup SHALL print exactly `dut`, `hw_id`, `path` and `size`, in that order:
the first three are strings and the last an integer. Default output SHALL render the same
four values as readable text. `dut` SHALL be the source document's `model`, `hw_id` the
requested board, and `path`/`size` the confirmed publish answer. No `file` member SHALL
remain, and stdout SHALL stay empty until every step succeeds.

#### Scenario: JSON output

- **WHEN** `hand device setup --device 05B8FFD649769855 --json` succeeds from a product directory
- **THEN** stdout is one object with exactly `dut`, `hw_id`, `path` `/product/plugin.pkg` and integer `size`

#### Scenario: Default output

- **WHEN** the same publish runs without `--json`
- **THEN** stdout carries the same four values as readable text, not JSON

#### Scenario: A failure prints nothing

- **WHEN** any step fails
- **THEN** stdout stays empty and the object is never partially printed

### Requirement: Discovery is independent of board control

`hand device list` SHALL obtain fields from USB metadata and the existing RAM package
cache, without performing a request-triggered control read or consulting host identity
files. The independent enumeration cache-fill trigger MAY already have read the board.
USB enumeration failure SHALL be `device-discovery-failed` and produce no partial stdout.

#### Scenario: Control link cannot be opened

- **WHEN** a board's control interface enumerates but another process has opened its serial device
- **THEN** discovery still reports the board from USB metadata, using whatever cache entry is available

#### Scenario: USB enumeration fails

- **WHEN** the host cannot complete USB serial metadata enumeration
- **THEN** the command exits non-zero as `device-discovery-failed` and emits no partial device list

### Requirement: Device discovery IPC

The daemon SHALL expose parameter-free `device.list`, enumerate USB metadata on each
request, and derive published configuration from its RAM cache. It SHALL NOT reload a host
identity directory. The successful result SHALL keep the `{"devices":[...]}` shape.

#### Scenario: Discovery follows a hotplug

- **WHEN** a board enumerates after an earlier `device.list` request
- **THEN** the next request includes it without a daemon restart, with configuration determined by the current cache

#### Scenario: Discovery follows a configuration change

- **WHEN** a confirmed publish replaces an attached board's cached package
- **THEN** the next list names it by that package's `model` and reports `configured` true, without reading a host binding

### Requirement: Live status exit codes

Status SHALL exit `0` when at least one board enumerated and, if `--device` was supplied,
the selected board is reachable. It SHALL exit nonzero for an empty bench, an unreachable
selected board or a discovery/selection failure. Discovery/selection failures SHALL leave
stdout empty; unfiltered status SHALL report all enumerated boards even if some are unreachable.

#### Scenario: No board enumerates

- **WHEN** no board enumerates and no `--device` is given
- **THEN** the command exits nonzero and its JSON output is `{"devices":[]}`

#### Scenario: The named board does not answer

- **WHEN** `--device` names an enumerated board that does not answer
- **THEN** the command reports its unreachable entry and exits nonzero; an unenumerated selector instead fails as `channel-not-found` with no result

#### Scenario: An unnamed board is unreachable

- **WHEN** several boards enumerate and one cannot be read, without `--device`
- **THEN** the command reports every board, annotates the unreadable one and exits `0`

#### Scenario: Discovery fails

- **WHEN** USB enumeration fails
- **THEN** the command exits nonzero as `device-discovery-failed` and stdout stays empty

### Requirement: Host-side faults are distinguishable

An unreadable or invalid setup source document, or a script that cannot travel, SHALL fail
as `config-invalid` before any daemon is asked. Removed `--alias` SHALL be an argument-parser
error, not a host configuration lookup or alias-conflict check.

#### Scenario: The document is broken

- **WHEN** the `--from` document does not parse, or its script cannot travel
- **THEN** setup fails as `config-invalid` before any daemon request is sent

### Requirement: A dump selects its board by alias, hw_id or the only board

`--device` SHALL be forwarded as typed, rejected only when empty, and resolved by the daemon
against enumerated `hw_id`s only, or the only board when absent. A model is not a selector.
Unmatched selection SHALL be `channel-not-found`; several boards without a selector SHALL
be `channel-attribution-ambiguous` naming every candidate `hw_id`. Neither failure SHALL
perform a dump read or write.

#### Scenario: An alias selects its board

- **WHEN** `hand device dump --to out --device front-lock` names a published model rather than an enumerated `hw_id`
- **THEN** it fails as `channel-not-found`, reads no package and writes nothing

#### Scenario: The only board answers without a selector

- **WHEN** exactly one control port enumerates and `hand device dump --to out` runs without `--device`
- **THEN** the package is read from that board and `hw_id` names it

#### Scenario: A selector that names nothing is refused

- **WHEN** `--device` names no enumerated `hw_id`
- **THEN** the command fails as `channel-not-found` naming the spelling, nothing is written and stdout is empty

## ADDED Requirements

### Requirement: A board's identity is its package

A DUT SHALL be identified by the board's `hw_id`, which is the USB serial number the
board enumerates with, and named by the `model` of the package it publishes at
`/product/plugin.pkg`. No host binding file SHALL declare, name or bind a board. A board
that publishes no valid package SHALL NOT execute `call` or `download` or be granted a
channel lease; the request SHALL fail as `config-invalid` hinting `hand device setup`.

#### Scenario: A published board is configured from any directory

- **WHEN** a board publishes a package whose `model` is `stm32h743` and `hand device list`
  runs from a working directory holding no `.hand/`
- **THEN** the entry carries `dut` `stm32h743`, `hw_id`, `online` `true` and `configured` `true`

#### Scenario: An unpublished board is implicit

- **WHEN** a board enumerates and publishes no package
- **THEN** the entry carries `dut` equal to its `hw_id` and `configured` `false`

#### Scenario: No host file is consulted

- **WHEN** a file under `%APPDATA%\hand\devices\` or `~/.config/hand/devices/` declares an
  alias for the attached board
- **THEN** that file is not read, and the board is listed exactly as it would be without it

#### Scenario: A no-UART package still identifies the board

- **WHEN** the cached package validates with a download target omitting channel
- **THEN** the board is configured and named by its model without a CH344 or target UART prerequisite

### Requirement: The package is read once per session

The daemon SHALL read a board's `/product/plugin.pkg` once per control session, at the
first enumeration that reports the board's control port, and SHALL keep the bytes and the
result of validating them in memory for that session. Cache fill SHALL require no REPL
interface and SHALL be independent of whether a script warm-up is due.

#### Scenario: The first enumeration reads the package

- **WHEN** a board enumerates for the first time in a daemon session
- **THEN** one `fs.get` of `/product/plugin.pkg` is performed on its control session and no
  document-dependent request performs its own read; explicit `device.read` remains an exception

#### Scenario: A control-only board is cached

- **WHEN** a board enumerates its control port but no MicroPython REPL port
- **THEN** its package is still read and cached once, list derives `dut` and `configured` from
  it, and no script delivery is enqueued

#### Scenario: A replugged board is read again

- **WHEN** a board stops enumerating and later enumerates again in the same daemon session
- **THEN** the package is read once more at the new session's first enumeration

### Requirement: A publish refreshes the cached package

A `device.provision` whose read-back agreed SHALL replace the cached package with the
compared bytes without a read.

#### Scenario: A publish refreshes the cache

- **WHEN** `hand device setup` publishes bytes the daemon compared equal
- **THEN** the cache holds those bytes and no second `fs.get` is performed

### Requirement: A broken package is cached as broken

A package that fails validation SHALL be cached together with the reason, and requests
SHALL NOT re-read it. A request that needs the document SHALL fail as `config-invalid`
naming `/product/plugin.pkg`, the reason and hinting `hand device setup`.

#### Scenario: A broken package is not re-read

- **WHEN** the cached package failed validation and `hand call`, `hand download` and `hand device list`
  follow
- **THEN** each is answered from the cache, none performs a control read, and the first two fail
  as `config-invalid` hinting `hand device setup`

### Requirement: `plugin info` and `device dump` read the board

A `device.read` of the package path SHALL always read the board, and SHALL refresh the
cached package with the bytes it read when the read succeeds.

#### Scenario: `plugin info` and `device dump` read the board

- **WHEN** `hand plugin info` or `hand device dump` names a board
- **THEN** the package bytes are read over the control session on that request, not served from
  the cache

### Requirement: The product document is resolved by `model`

For every request that needs a product document - `call`, `download` and a channel lease -
the daemon SHALL resolve the document by one rule, against the working
directory the requesting command carried. When that directory holds `.hand/plugin.json` that
loads under the document rules and whose `model` equals the cached package's `model`, that
document and the script it names are used and reported with `source` `local`.

#### Scenario: A matching local document is the newest

- **WHEN** the requesting command's working directory holds `.hand/plugin.json` with `model` `stm32h743`, the
  board's package carries the same `model`, and the local script differs from the package's
- **THEN** `hand call` delivers the local script and reports `source` `local` and the local
  document's path

#### Scenario: A local document for an unpublished board

- **WHEN** the requesting command's working directory holds `.hand/plugin.json` with `model` `stm32h743` and the
  attached board publishes no package
- **THEN** `hand call` and `hand download` fail as `config-invalid` hinting `hand device setup`

### Requirement: No local document uses the board's package

When the requesting command's working directory holds no `.hand/plugin.json`, the cached package's
manifest section and script section SHALL be used and reported with `source` `board`.

#### Scenario: No local document uses the board

- **WHEN** the requesting command's working directory holds no `.hand/plugin.json` and the board publishes
  a valid package
- **THEN** `hand call` delivers the package's script section and reports `source` `board` with
  `/product/plugin.pkg` as both document and script

### Requirement: A differing or broken local document is refused

When `.hand/plugin.json` exists under the requesting command's working directory and its `model`
differs from the cached package's, or the document fails a document rule, the request SHALL fail
as `config-invalid` naming the local document and, for a differing `model`, both models.

#### Scenario: A different model is refused

- **WHEN** the requesting command's working directory holds `.hand/plugin.json` with `model` `rearlock-bl618`
  and the attached board's package carries `model` `stm32h743`
- **THEN** `hand call` and `hand download` fail as `config-invalid` naming the local document,
  `stm32h743` and `rearlock-bl618`, and nothing runs

#### Scenario: A broken local document is not replaced by the board copy

- **WHEN** the requesting command's working directory holds `.hand/plugin.json` that exists but fails a
  document rule, and the board publishes a valid package
- **THEN** the request fails as `config-invalid` naming that document, and nothing runs

#### Scenario: Two directories resolve differently on one daemon

- **WHEN** two directories each hold a `.hand/plugin.json` with the board's `model` and different
  scripts, and `hand call` runs once from each against the same daemon
- **THEN** each call delivers its own directory's script, reports `source` `local` with its own
  path, and the second reports `injected` `true`

### Requirement: The warm-up delivers the board's script

The daemon SHALL warm a board unprompted, once per session for this trigger, at the first
enumeration that reports its control and MicroPython REPL ports, with the cached package's
script section. The warm-up SHALL consult no working directory, because no request triggered
it. A request that resolves a local document SHALL deliver that document's script when its
bytes differ from the session's held digest, exactly as the delivery rule already prescribes.

#### Scenario: A matching local document is warmed

- **WHEN** a board enumerates, and a `hand call` from a directory holding a matching `.hand/plugin.json`
  follows
- **THEN** the warm-up delivered the package's script, the call delivers the local script because its
  bytes differ, and the call reports `injected` `true` and `source` `local`

#### Scenario: A mismatching model warms nothing extra

- **WHEN** a board is warmed from its package and a `hand call` from a directory whose `.hand/plugin.json`
  declares a `model` the package does not follows
- **THEN** the call fails as `config-invalid` naming both models, and the warm-up's delivery stands

### Requirement: Selection is by `hw_id` or the only board

Single-board operations SHALL select an enumerated `hw_id` via `--device`, or the only
board when omitted. No match SHALL be `channel-not-found`; several boards without a
selector SHALL be `channel-attribution-ambiguous` naming every `hw_id`. `model` and `--dut`
SHALL NOT be selectors. Unfiltered list/status SHALL report all enumerated boards.

#### Scenario: The only board answers without a selector

- **WHEN** one board enumerates and `hand call step` runs with no `--device`
- **THEN** the call runs on that board and reports its `hw_id`

#### Scenario: Two boards need a selector

- **WHEN** two boards enumerate and `hand download` runs with no `--device`
- **THEN** it fails as `channel-attribution-ambiguous` naming both `hw_id`s and hinting `--device`

#### Scenario: A model is not a selector

- **WHEN** `hand call step --device stm32h743` runs
- **THEN** it fails as `channel-not-found` naming the spelling and hinting the 16-digit form

#### Scenario: A board that is not attached

- **WHEN** `--device` names a board that does not enumerate
- **THEN** the command fails as `channel-not-found` naming the spelling, and no port is opened

#### Scenario: Channel commands take `--device`

- **WHEN** `hand channel read serial:0 --dut front-lock` runs
- **THEN** the argument parser rejects `--dut` with exit status `2`, and `--device` is accepted
  as the selector

### Requirement: `device setup` publishes and writes nothing locally

`hand device setup [--from <FILE>] --device <HW_ID> [--json]` SHALL settle the host rules -
the hardware ID's shape, the document at `--from` through the plugin loader, the package
built from it - and then publish that package at `/product/plugin.pkg`, read it back and
compare. It SHALL write no local file. `--from` SHALL default to `.hand/plugin.json` under
the working directory. It SHALL NOT accept `--alias`. The answer SHALL carry `dut` (the
document's `model`), `hw_id`, `path` and `size`.

#### Scenario: Setup from the default document

- **WHEN** `hand device setup --device 08DBBFF88E249747` runs in a directory holding a valid
  `.hand/plugin.json`
- **THEN** that document's package is published, and the answer's `dut` is its `model`

#### Scenario: No local write

- **WHEN** setup publishes and compares successfully
- **THEN** no file outside the working directory is created or changed

#### Scenario: An explicit alias is refused

- **WHEN** `--alias` is given
- **THEN** the argument parser rejects the invocation with exit status `2`

#### Scenario: Republishing is unconditional

- **WHEN** setup runs twice with the same document and board
- **THEN** the same bytes are published and confirmed both times, and both runs exit `0`

#### Scenario: Setup publishes a SWD target without a UART

- **WHEN** the valid source document declares a SWD target with no channel
- **THEN** setup publishes and compares its package without UART borrowing, adding no binding or hardware ID to its manifest

### Requirement: Channel settings come from the document

Channel settings SHALL merge document entries over defaults: 115200 baud, 8 data bits,
no parity, one stop bit, no flow control, LF and a 4 MiB ring. Binding SHALL use the cached
manifest; a lease SHALL use the request-resolved document. No per-DUT host binding or
override file SHALL contribute values, and no command SHALL write one.

#### Scenario: A product default applies

- **WHEN** the cached manifest declares 921600 baud for `serial:0`
- **THEN** that channel opens at 921600 with the other fields at their built-in defaults

#### Scenario: A local document's baud rate is lent

- **WHEN** the requesting command's `.hand/plugin.json` matches the board's package by `model` and declares a
  `baud_rate` the cached manifest does not
- **THEN** the lease lends the channel at the local document's rate

### Requirement: `channel ls` reads no document

`hand channel ls` SHALL report each bound channel's state from the daemon's own binding and
SHALL read neither the board's package nor the local document. It SHALL list the channels of
the selected board, or of the bench's only board without `--device`.

#### Scenario: A broken package does not change the list

- **WHEN** the selected board's cached package failed validation
- **THEN** `channel ls` answers the four channels with their state and no warning

## REMOVED Requirements

### Requirement: Minimal identity configuration

**Reason**: A board's identity is its `hw_id` and its published package; the per-user file
duplicated both and went stale.
**Migration**: Run `hand device setup --device <hw_id>` from the product's directory so the
board publishes the package; delete the files under the identity directory at will.

### Requirement: Plugin document and installed binding

**Reason**: No binding is installed; `device setup` publishes and writes nothing.
**Migration**: None needed; the published package is the record.

### Requirement: `device setup` publishes the package, then writes the binding

**Reason**: The local write is gone; the publish-and-compare half is kept under "device setup
publishes and writes nothing locally".
**Migration**: None.

### Requirement: Alias conflicts are refused, never resolved

**Reason**: There is no alias.
**Migration**: Address boards by `hw_id`.

### Requirement: The identity configuration directory

**Reason**: The directory is not read.
**Migration**: None; existing files are orphans.
