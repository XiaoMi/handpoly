# Spec Delta

## MODIFIED Requirements

### Requirement: Attachment stream

`hand channel attach <CHANNEL>` SHALL connect stdin to writes and received
bytes to stdout, default to `--tail 0`, deliver replay before live bytes, and
allow concurrent attachments. A detach SHALL NOT stop capture. A lease or a
pending reservation SHALL fail new attachments at once, but existing attachments
SHALL remain connected and wait for same-board recovery without another attach
request or another tail replay. With raw mode active, `--record` SHALL still hold
received bytes and never stdin, JSON mode SHALL still emit one object per payload,
and stdin SHALL stay raw binary, escapes aside.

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

### Requirement: Attachment notifications

An accepted `channel.attach` SHALL use its dedicated connection for daemon `channel.data`,
`channel.lease`, and `channel.inputRefused`, and client `channel.input` and
`channel.inputEnd`. Data and input SHALL carry base64 payloads; input-end SHALL carry none.
Input while reserved, lent, or offline for post-lease recovery SHALL be refused with
`channel.inputRefused`, never with a structured error and never with a write; after a
successful lend, no queued attachment input SHALL write to the leased port. Lease
lifecycle and input-refusal notifications SHALL NOT change the two accepted client
notification methods.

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

### Requirement: Attachment recording

`attach --record <FILE>` SHALL create or truncate the file and record the same received replay and live bytes as raw stdout. Recording SHALL exclude local stdin data and remain raw binary when `--json` is used. Lifecycle notices, timestamps, and input-refusal warnings SHALL NOT enter the recording.

#### Scenario: JSON attachment with recording

- **WHEN** an attachment uses both `--record capture.bin` and `--json`
- **THEN** stdout is JSONL while `capture.bin` contains only the received binary bytes

#### Scenario: Recording spans a lease

- **WHEN** a recorded attachment receives bytes before lending and after same-board recovery
- **THEN** one uninterrupted record file contains those captured bytes in order, without lifecycle text, rejected input, synthetic gap bytes, or repeated history

### Requirement: Attachment JSONL streaming

With `attach --json`, the payload of each received `channel.data` notification SHALL become one JSON object line with exactly `dut`, `channel`, and base64 `data`. Attachment stdin SHALL remain raw bytes rather than JSONL. `channel.lease` and `channel.inputRefused` notices SHALL be rendered only on stderr and SHALL NOT add objects or fields to stdout.

#### Scenario: Binary chunk

- **WHEN** an attachment in JSON mode receives bytes `00 ff 0a`
- **THEN** stdout emits one JSONL object whose `data` decodes from base64 to those exact bytes

#### Scenario: Lease notices do not change JSON framing

- **WHEN** an attachment in JSON mode waits through lending, release, and recovery
- **THEN** stdout contains only the existing three-field channel-data objects, and timestamped lifecycle progress appears on stderr

## ADDED Requirements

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
