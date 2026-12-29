# Spec Delta

## Purpose

Provides daemon-owned, continuously captured serial channels for one HAND board, with deterministic CH344 attribution and consistent buffered, interactive, and scripting interfaces.

## ADDED Requirements

### Requirement: Single-board channel attribution

The daemon SHALL bind channels only for exactly one distinct online HAND `hw_id`, after repeated control-interface reports collapse, and one complete CH344 `1a86:55d5` interface set. The MCU `hw_id` SHALL identify the board; CH344 serials SHALL be diagnostic only.

#### Scenario: One board and one complete bridge

- **WHEN** one online HAND control interface reports `hw_id` `05B8FFD649769855` and CH344 interfaces `0`, `2`, `4`, and `6` are present exactly once
- **THEN** the daemon binds four channels to that `hw_id`, regardless of the CH344 serial value

#### Scenario: Configured board alias

- **WHEN** the uniquely bound `hw_id` belongs to a DUT configured as `front-lock`
- **THEN** the channels belong to DUT `front-lock` while retaining the same hardware identity

### Requirement: Explicit CH344 interface mapping

CH344 interfaces `0`, `2`, `4`, and `6` SHALL map respectively to `serial:0`, `serial:1`, `serial:2`, and `serial:3`. Attribution MUST NOT use tty names, COM names, or enumeration indexes to determine a locator.

#### Scenario: Host enumeration order changes

- **WHEN** the same four CH344 interfaces arrive in a different order and their OS port names have changed
- **THEN** each interface still maps to its specified `serial:N` channel

### Requirement: Ambiguous attribution is refused

A new attribution attempt with fewer than four required CH344 ports, distinct ports claiming one required interface, missing interface metadata, an unexpected interface, or multiple online HAND `hw_id`s SHALL fail as `channel-attribution-ambiguous`. The daemon SHALL NOT open an ambiguous port or emit a partial result.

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
- **THEN** channel attribution fails as `channel-attribution-ambiguous`, and `--dut` does not bypass the failure

### Requirement: Channel discovery failures

USB enumeration faults and invalid HAND control-interface identity metadata SHALL surface as `device-discovery-failed`; they SHALL NOT be relabeled as attribution ambiguity or produce partial channel output.

#### Scenario: USB enumeration fails

- **WHEN** the host cannot enumerate serial metadata for a channel command
- **THEN** the command fails as `device-discovery-failed` and opens no channel port

#### Scenario: HAND identity is malformed

- **WHEN** a HAND control interface has a missing or malformed `hw_id`
- **THEN** channel discovery fails as `device-discovery-failed` using the existing identity validation rule

### Requirement: Daemon-owned capture survives clients and link loss

The daemon SHALL hold each channel handle and bounded ring buffer independently of CLI processes. Capture SHALL continue without attachments; buffers SHALL survive detach and offline transitions and SHALL be discarded when the daemon exits.

#### Scenario: No client is attached

- **WHEN** bytes arrive while no `channel attach` client exists
- **THEN** the daemon appends them to the channel ring for later reads

#### Scenario: Client detaches

- **WHEN** an attachment closes after earlier bytes were captured
- **THEN** the daemon keeps capturing and retains the ring without starting a new channel lifecycle

#### Scenario: Daemon restarts

- **WHEN** the daemon stops and a new daemon starts
- **THEN** no capture bytes from the previous daemon are reported as retained history

### Requirement: Bounded capture history

Each channel SHALL retain at most its configured ring capacity, defaulting to 4 MiB. When full, the oldest bytes SHALL be discarded so memory remains bounded.

#### Scenario: Ring wraps

- **WHEN** more than the configured capacity arrives without being read
- **THEN** a subsequent `--tail all` returns only the most recent retained bytes in original order

### Requirement: Offline detection and automatic recovery

A previously bound channel SHALL become `offline` when its board or CH344 disappears, or its port cannot be opened, including when another process holds it. The daemon SHALL close a failed handle, retain history, retry automatically, and resume capture after unique attribution and opening succeed.

#### Scenario: Board is unplugged

- **WHEN** a bound board stops enumerating
- **THEN** its four channels become `offline`, their buffers remain available, and replacement hardware is not selected as the same board

#### Scenario: Established bridge loses an interface

- **WHEN** an already bound board remains present but its CH344 set becomes incomplete
- **THEN** its channels become `offline`, their buffers are retained, and reconciliation retries until the complete unambiguous set returns

#### Scenario: Port is occupied

- **WHEN** attribution succeeds but another process prevents the daemon from opening `serial:1`
- **THEN** `serial:1` becomes `offline` without changing the other channels' identities, and the daemon retries the open

#### Scenario: Bridge returns

- **WHEN** the same bound board and a complete unambiguous CH344 set return after an offline interval
- **THEN** capture resumes into the retained rings without requiring a daemon restart

### Requirement: Conflicting snapshots after binding

After binding, duplicate or unexpected interfaces and multiple `hw_id`s SHALL close active handles, mark channels `offline`, and retain the binding and rings. While the conflict persists, all four channel commands SHALL report `channel-attribution-ambiguous` instead of applying their ordinary offline behavior; when the same complete unique binding returns, capture SHALL resume into those rings.

#### Scenario: Conflict appears

- **WHEN** a second distinct HAND `hw_id` appears after channels were capturing
- **THEN** their handles close and their logical state becomes `offline`, while channel commands report attribution ambiguity

#### Scenario: Conflict clears

- **WHEN** the conflicting snapshot clears and the originally bound `hw_id` and complete CH344 set are unique again
- **THEN** capture resumes without discarding the pre-conflict capture history

### Requirement: First-version state boundaries

This version SHALL produce only `capturing` and `offline` states; `lent` is reserved for a later download change. It SHALL NOT claim mux-aware offline detection: an enumerated or silent CH344 port alone SHALL NOT be treated as evidence of a mux transition.

#### Scenario: UART mux switches away

- **WHEN** a mux switches a UART away while its CH344 port remains enumerated and openable
- **THEN** this version does not report a mux-derived `offline` transition

#### Scenario: No download integration

- **WHEN** no separate download capability has lent a channel
- **THEN** no channel command invents a `lent` transition or exclusive-tool handoff

### Requirement: Canonical channels and configured aliases

Every bound board SHALL expose `serial:0` through `serial:3`. Optional DUT configuration SHALL assign aliases and serial settings to those channels; each alias SHALL be unique for its DUT and resolve to one canonical channel. Every reconciliation SHALL validate all DUT files, and any invalid channel configuration SHALL fail all four channel commands as `config-invalid`.

#### Scenario: Unconfigured board

- **WHEN** an implicit DUT is bound with no channel configuration
- **THEN** all four canonical channels are available with default serial settings and buffer capacities

#### Scenario: Alias resolves

- **WHEN** configuration assigns alias `burn` to `serial:0`
- **THEN** every command accepting `burn` operates on `serial:0` and reports the canonical name in its result

#### Scenario: Settings without an alias

- **WHEN** a channel entry overrides only `baud_rate` and omits `alias`
- **THEN** the override is valid and the listed channel retains a null alias

#### Scenario: Conflicting aliases

- **WHEN** two configured channels of one DUT claim alias `burn`
- **THEN** channel configuration fails as `config-invalid` and names the conflicting file

### Requirement: Channel configuration values

`baud_rate` SHALL be a nonzero `u32`; `buffer_bytes` SHALL be a positive integer fitting the host `usize`, with sub-64-KiB values allowed. `line_ending` SHALL be a JSON string whose decoded UTF-8 bytes are appended, and SHALL be valid when empty.

#### Scenario: Invalid numeric values

- **WHEN** baud or capacity is zero, negative, or overflows its accepted representation
- **THEN** configuration fails as `config-invalid` and names the file

#### Scenario: Small capture capacity

- **WHEN** `buffer_bytes` is a positive value smaller than 64 KiB
- **THEN** the capacity is valid and the ring remains bounded to that size

#### Scenario: Driver rejects a valid baud value

- **WHEN** configuration supplies a nonzero `u32` baud rate that the serial driver cannot apply
- **THEN** the affected channel becomes `offline` at open time rather than being misreported as malformed JSON

### Requirement: DUT selection

Channel commands SHALL accept `--dut <DUT>` as a configured alias or `hw_id`. When omitted, they SHALL use the sole bound DUT; when supplied, it SHALL match that DUT. The flag SHALL NOT override attribution ambiguity.

#### Scenario: Optional DUT on one board

- **WHEN** one board is bound and the caller omits `--dut`
- **THEN** the command addresses that board without additional selection

#### Scenario: DUT does not match

- **WHEN** `--dut other-lock` does not identify the bound board
- **THEN** the command fails as `channel-not-found` and performs no channel I/O

### Requirement: Channel listing

When a board is bound, `hand channel ls [--dut <DUT>] [--json]` SHALL report four rows in locator order with `dut`, `channel`, `alias`, `transport`, and `state`. The table headers SHALL be `DUT`, `CHANNEL`, `ALIAS`, `TRANSPORT`, and `STATE`.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object with only a `channels` array, aliases use `null` when absent, transport is `serial`, and rows run from `serial:0` to `serial:3`

#### Scenario: Nothing has been bound

- **WHEN** configuration is valid or absent, no HAND board is online, and no earlier binding exists
- **THEN** the list is empty, human output says no channels were found, JSON is `{"channels":[]}`, and the command exits `0`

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

`hand channel read <CHANNEL>` SHALL non-destructively read retained bytes, defaulting to `--tail 4k`; `--tail 0` SHALL return an empty payload. It SHALL remain readable while offline and SHALL write raw bytes without an added newline by default.

#### Scenario: Repeated read

- **WHEN** the same channel is read twice without new bytes arriving
- **THEN** both reads return the same selected bytes and neither consumes them

#### Scenario: Offline history

- **WHEN** an offline channel retains bytes matching the requested tail
- **THEN** `read` returns those bytes successfully rather than requiring an open port

#### Scenario: JSON read

- **WHEN** `read --json` succeeds
- **THEN** stdout is one object with exactly `dut`, `channel`, and base64 `data` fields

### Requirement: Full-duplex channel attachments

`hand channel attach <CHANNEL>` SHALL connect stdin to channel writes and received bytes to stdout. It SHALL default to `--tail 0`, replay a requested tail before live bytes, allow concurrent attachments, and detach on connection closure without stopping capture.

#### Scenario: Replay joins live capture

- **WHEN** an attachment requests a nonempty tail while new bytes arrive
- **THEN** each selected replay byte and each subsequent live byte is delivered once, in capture order, without a gap or duplicate at the boundary

#### Scenario: Multiple attachments

- **WHEN** two clients attach to one channel
- **THEN** both receive captured bytes and either client can write without obtaining exclusive ownership

#### Scenario: Attach while offline

- **WHEN** a known channel is offline
- **THEN** attach delivers any requested retained tail and remains attached to receive bytes if capture resumes

#### Scenario: Client closes

- **WHEN** one attachment's process or connection closes
- **THEN** that attachment detaches, other attachments remain usable, and daemon capture continues

#### Scenario: Attachment cannot keep up

- **WHEN** one attachment exhausts its fixed 4 MiB delivery capacity
- **THEN** only that attachment closes with `channel-client-too-slow`, while capture and other attachments continue

### Requirement: Attachment recording

`attach --record <FILE>` SHALL create or truncate the file and record the same received replay and live bytes as raw stdout. Recording SHALL exclude local stdin data and remain raw binary when `--json` is used.

#### Scenario: JSON attachment with recording

- **WHEN** an attachment uses both `--record capture.bin` and `--json`
- **THEN** stdout is JSONL while `capture.bin` contains only the received binary bytes

### Requirement: Channel writes

`channel send` SHALL require either UTF-8 `<TEXT>` or `--raw <HEX>`. Text SHALL append the configured line ending, defaulting to LF; raw hex SHALL be even-length and unmodified. A successful result SHALL report actual bytes written, including any line ending.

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

- **WHEN** send targets an offline channel
- **THEN** it fails as `channel-offline`, queues no delayed write, and emits no success payload

### Requirement: Channel JSON output

`channel ls` and `read` SHALL follow their list and object JSON shapes. Successful `send --json` SHALL return exactly `dut`, `channel`, and `sent`. Binary JSON payloads SHALL use base64; default `read` and `send` output SHALL NOT use JSON framing.

#### Scenario: Send result

- **WHEN** `hand channel send burn "AT" --json` writes three bytes to `serial:0`
- **THEN** stdout is one object equivalent to `{"dut":"front-lock","channel":"serial:0","sent":3}`

### Requirement: Attachment JSONL streaming

With `attach --json`, the payload of each received `channel.data` notification SHALL become one JSON object line with exactly `dut`, `channel`, and base64 `data`. Attachment stdin SHALL remain raw bytes rather than JSONL.

#### Scenario: Binary chunk

- **WHEN** an attachment in JSON mode receives bytes `00 ff 0a`
- **THEN** stdout emits one JSONL object whose `data` decodes from base64 to those exact bytes

### Requirement: Channel IPC methods

The daemon SHALL expose `channel.list`, `channel.read`, `channel.attach`, and `channel.send`, accepting optional `dut` plus `channel` and `tail` as applicable. Binary writes SHALL use base64 `data` and boolean `append_line_ending`. Invalid or ambiguous requests SHALL use structured errors without partial results.

#### Scenario: Method names are namespaced

- **WHEN** a client calls any of the four channel methods
- **THEN** the daemon dispatches it in the channel group and returns the same result shape used by CLI JSON output

#### Scenario: Unknown channel

- **WHEN** a request names neither a valid canonical channel nor a configured alias
- **THEN** the daemon answers `channel-not-found` and performs no port I/O

### Requirement: Attachment notifications

An accepted `channel.attach` SHALL use its dedicated connection for daemon `channel.data` notifications and client `channel.input` notifications. Both notifications SHALL carry base64 binary payloads; closing that connection SHALL detach only its owner.

#### Scenario: Live daemon data

- **WHEN** captured bytes are available after an attachment starts
- **THEN** the daemon sends `channel.data` with the bound DUT, canonical channel, and base64 data

#### Scenario: Interactive client input

- **WHEN** an attached client sends `channel.input`
- **THEN** the daemon decodes and writes its bytes to the attached channel without appending a line ending

#### Scenario: Notification connection closes

- **WHEN** the dedicated attachment connection closes
- **THEN** its subscription is removed while the daemon and other client connections continue operating
