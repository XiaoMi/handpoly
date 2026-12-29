# Spec Delta

## MODIFIED Requirements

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

### Requirement: Offline detection and automatic recovery

A previously bound channel that is neither reserved nor lent SHALL become `offline` when its board or CH344 disappears, or its port cannot be opened. The daemon SHALL close a failed handle, retain history, retry automatically, and resume capture after unique attribution and opening succeed.

#### Scenario: Board is unplugged

- **WHEN** a bound board whose channels are neither reserved nor lent stops enumerating
- **THEN** its four channels become `offline`, their buffers remain available, and replacement hardware is not selected as the same board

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

### Requirement: Conflicting snapshots after binding

After binding, conflicts SHALL close handles and apply `offline` only to channels that are neither reserved nor lent, while retaining the binding and rings. Ordinary operations and new lends SHALL report ambiguity; release SHALL remain available. Reserved/lent channels SHALL retain their acquisition/lent state without reopening.

#### Scenario: Conflict appears

- **WHEN** a second distinct HAND `hw_id` appears after channels were capturing without leases
- **THEN** their handles close and their logical state becomes `offline`, while ordinary channel operations report attribution ambiguity

#### Scenario: Conflict clears

- **WHEN** the conflicting snapshot clears and the originally bound `hw_id` and complete CH344 set are unique again
- **THEN** capture resumes without discarding the pre-conflict capture history

#### Scenario: Conflict during a lease

- **WHEN** an attribution conflict appears while one channel is lent
- **THEN** that channel remains lent with its ring intact, no handle is opened for it, and its owner can still release the lease

### Requirement: First-version state boundaries

Channels SHALL report `capturing`, `offline`, or `lent`; a successful lease is the only source of `lent`. Mux-aware offline detection remains unsupported. Daemon and CLI SHALL use the same version, protocol version SHALL remain `1`, and no unknown-state translation SHALL be added.

#### Scenario: UART mux switches away

- **WHEN** a mux switches a UART away while its CH344 port remains enumerated and openable
- **THEN** this version does not report a mux-derived `offline` transition

#### Scenario: No download integration

- **WHEN** no channel lease has been committed
- **THEN** no channel command invents a `lent` transition or exclusive-tool handoff

#### Scenario: Mixed-version deployment

- **WHEN** a daemon and CLI are deployed together
- **THEN** they use the same version and protocol `1`, without claiming that an older CLI can decode `lent`

### Requirement: Channel listing

When a board is bound, `hand channel ls [--dut <DUT>] [--json]` SHALL report four rows in locator order with `dut`, `channel`, `alias`, `transport`, and `state`. The table headers SHALL be `DUT`, `CHANNEL`, `ALIAS`, `TRANSPORT`, and `STATE`.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object with only a `channels` array, aliases use `null` when absent, transport is `serial`, and rows run from `serial:0` to `serial:3`

#### Scenario: Lent listing

- **WHEN** a channel is lent and no global configuration, discovery, or attribution failure blocks listing
- **THEN** its existing `state` field is `lent` and no lease, holder, token, or port field is added

#### Scenario: Nothing has been bound

- **WHEN** configuration is valid or absent, no HAND board is online, and no earlier binding exists
- **THEN** the list is empty, human output says no channels were found, JSON is `{"channels":[]}`, and the command exits `0`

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

### Requirement: Full-duplex channel attachments

`hand channel attach <CHANNEL>` SHALL connect stdin to writes and received bytes to stdout, default to `--tail 0`, replay before live bytes, and allow concurrent attachments. Detach SHALL NOT stop capture. Lease acquisition SHALL terminate affected attachments; attach to a reserved or lent channel SHALL fail immediately.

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

- **WHEN** a channel with attachments is being lent
- **THEN** those attachments terminate with `channel-lent`, no new delivery starts after reservation, and already-issued pre-lease data may finish before the terminal error

#### Scenario: Attach while lent

- **WHEN** a known channel is lent or reserved for a pending lease
- **THEN** attach fails immediately as `channel-lent` rather than waiting for release or starting replay

#### Scenario: Client closes

- **WHEN** one attachment's process or connection closes
- **THEN** that attachment detaches, other attachments remain usable, and daemon capture continues unless an owned lease is also being released

#### Scenario: Attachment cannot keep up

- **WHEN** one attachment exhausts its fixed 4 MiB delivery capacity
- **THEN** only that attachment closes with `channel-client-too-slow`, while capture and other attachments continue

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

An accepted `channel.attach` SHALL use its dedicated connection for daemon `channel.data` and client `channel.input`, both with base64 payloads. Input while reserved or lent SHALL fail as `channel-lent`; after a successful lend, no queued attachment input SHALL write to the leased port.

#### Scenario: Live daemon data

- **WHEN** captured bytes are available after an attachment starts and before any lease reservation
- **THEN** the daemon sends `channel.data` with the bound DUT, canonical channel, and base64 data

#### Scenario: Interactive client input

- **WHEN** an attached client sends `channel.input` while its channel is capturing and not reserved
- **THEN** the daemon decodes and writes its bytes to the attached channel without appending a line ending

#### Scenario: Input races lease acquisition

- **WHEN** attachment input was queued before lease reservation or arrives after reservation
- **THEN** pre-reservation queued input may finish before the close acknowledgement, later input fails as `channel-lent`, and no input writes after lend succeeds

#### Scenario: Notification connection closes

- **WHEN** the dedicated attachment connection closes
- **THEN** its subscription is removed while the daemon and other client connections continue operating

## ADDED Requirements

### Requirement: Atomic channel lease acquisition

`channel.lend` SHALL atomically reserve a nonempty bound channel group, close every target daemon handle, and commit `lent` only after all closures are acknowledged. Success SHALL return one opaque token and canonical port attribution; failure SHALL NOT expose a partial lease.

#### Scenario: Successful group lend

- **WHEN** a request with an id supplies optional `dut`, canonical names or aliases in `channels`, and a nonempty `holder`
- **THEN** every resolved target is reserved without duplicates, all target fds are closed before success, and the result contains exactly `lease`, `hw_id`, `dut`, and canonical-channel-sorted `channels` objects with exactly `channel` and `port`

#### Scenario: Bound offline channel is lent

- **WHEN** a known bound channel is offline and has no lease conflict
- **THEN** lend may succeed without opening its port, but the result does not guarantee that an external opener will succeed

#### Scenario: Invalid group is rejected

- **WHEN** `channels` is empty, aliases resolve to a duplicate, `holder` is empty, or required parameters are malformed
- **THEN** the daemon answers `invalid-request`, closes no handle, and creates no lease

#### Scenario: Conflict rejects the whole group

- **WHEN** any requested channel is lent or reserved, including when the same owner retries an identical active lend
- **THEN** the entire request fails as `channel-lent`, no new token is issued, and nonconflicting members of the requested group are not lent

#### Scenario: Close acknowledgements gate commit

- **WHEN** one target has not acknowledged its fd closure
- **THEN** lend does not return success or publish a partial lent group, other clients' list/read and unrelated-channel operations continue without waiting for that ack, and commit occurs only after every target acknowledges

#### Scenario: Close outcome is uncertain

- **WHEN** acquisition cannot obtain a definitive close acknowledgement for every target
- **THEN** it does not report success or reopen any affected port, and cancellation or loss of an acknowledgement alone does not establish closure or authorize rollback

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

### Requirement: Lease during hardware changes

Hotplug and attribution changes SHALL NOT offline, reopen, resize, remap, or retire a reserved or lent channel before acquisition resolves or release occurs. A different `hw_id` SHALL NOT inherit a pending/active lease or its ring. Release SHALL remain available through global errors and SHALL permit fresh replacement afterward.

#### Scenario: Original hardware disappears and returns

- **WHEN** the original board or bridge disappears and later returns while a lease is active
- **THEN** the channel stays lent with its old ring and settings, and release uses the latest same-board attribution for recovery

#### Scenario: Different board appears during acquisition or a lease

- **WHEN** a singleton snapshot reports a different `hw_id` while a group is reserved or any lease is active
- **THEN** the old lifecycle is retained, reserved/lent channels keep their ports, settings, and rings, other channels become offline, and no lease or attachment is transferred to the new board

#### Scenario: Release after replacement

- **WHEN** the old lease is released while a different `hw_id` is the latest singleton binding
- **THEN** the old lease ends and replacement creates a new lifecycle with fresh rings rather than resuming old capture into the new board

#### Scenario: Release through global failures

- **WHEN** configuration, discovery, or attribution is failing while a lease is active
- **THEN** the owner can release and disconnect cleanup can proceed, while subsequent recovery reports or retains the applicable failure instead of opening an unsafe port

#### Scenario: Configuration changes during a lease

- **WHEN** valid serial settings or ring capacity change while a channel is lent
- **THEN** reconciliation validates the configuration but defers settings and ring changes for that channel until release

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
