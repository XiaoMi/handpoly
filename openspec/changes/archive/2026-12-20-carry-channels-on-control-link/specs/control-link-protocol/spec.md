# Spec Delta

## MODIFIED Requirements

### Requirement: The canonical vectors are reproduced

The firmware's own encoder SHALL produce the canonical response vectors of this
repository's `control-link` capability exactly, delimiters included — it
sends no requests, so `ping.req.bin` and `stream-open.req.bin` are decoder
fixtures on this side — and its decoder SHALL accept the canonical request vectors
and reject the negative vector as `malformed-frame`. Those files SHALL be read in
place from `openspec/fixtures/control-link/`; no copy or snapshot SHALL be kept.

#### Scenario: The response vector matches

- **WHEN** the firmware encodes a ping result from the pinned values, including an `uptime` past 2^32
- **THEN** its bytes equal `pong.res.bin`

#### Scenario: The board description vector matches

- **WHEN** the firmware encodes a board description from the pinned values, in the declaration shape this version defines
- **THEN** its bytes equal `describe.res.bin`

#### Scenario: The stream vectors match

- **WHEN** the firmware encodes the pinned `stream.open` answer and the pinned `stream.data` frame
- **THEN** their bytes equal `stream-open.res.bin` and `stream-data.bin`

#### Scenario: The error vector matches

- **WHEN** the firmware answers a `ping` whose `params` is text
- **THEN** its bytes equal `error.res.bin`

#### Scenario: The request vector decodes

- **WHEN** the firmware decodes `ping.req.bin`
- **THEN** it reads `id` 1, method `ping` and no `params`, and answers with the result for that id

#### Scenario: The board description request vector decodes

- **WHEN** the firmware decodes `describe.req.bin`
- **THEN** it reads `id` 1, method `board.describe` and no `params`, and answers with the description for that id

#### Scenario: The stream request vector decodes

- **WHEN** the firmware decodes `stream-open.req.bin`
- **THEN** it reads `id` 2, method `stream.open` and `stream` `0`, and answers with the result for that id

#### Scenario: The negative vector is rejected

- **WHEN** the firmware decodes `invalid-indefinite.bin`, whose payload uses an indefinite-length form
- **THEN** it reports `malformed-frame` instead of a request

## ADDED Requirements

### Requirement: The stream methods are dispatched

A request whose `method` is `stream.open`, `stream.close`, `stream.configure` or
`stream.write` SHALL reach the stream handler and SHALL NOT be answered
`unsupported-method`. A request naming a stream the board does not declare, or an
operation the stream's state refuses, SHALL be answered `invalid-params` naming the
offending member, and SHALL NOT change any stream.

#### Scenario: A stream request reaches the handler

- **WHEN** a request names `stream.open` with `stream` `0` and the board declares stream `0`
- **THEN** its answer is a result carrying `transport` and `frames`, not `unsupported-method`

#### Scenario: An undeclared stream

- **WHEN** a request names `stream.write` with `stream` `7` and the board declares no stream `7`
- **THEN** the answer is `invalid-params` naming `stream`

#### Scenario: A second open is refused

- **WHEN** a stream is open and a request names `stream.open` for it again
- **THEN** the answer is `invalid-params` naming `stream`, and the open stream keeps capturing

### Requirement: Stream data is moved under bounded service

Core 0's io task SHALL move a bounded amount of data per service round between a
stream's source and the control link's output, and SHALL NOT wait for the source
to accept a byte, for the host to read, or for the USB stack. While a stream is
open the REPL, the control link's request answering and the DAP channel SHALL keep
being served.

#### Scenario: A slow host

- **WHEN** the host stops reading the control link while a stream's source keeps producing
- **THEN** the stream's buffer fills, the excess is dropped, and the REPL and the DAP channel still answer

#### Scenario: A slow source

- **WHEN** a stream's lines cannot take more bytes while the host keeps writing to the stream
- **THEN** `stream.write` answers the number taken, the rest is not queued, and the control link keeps answering requests

#### Scenario: Bounded work per round

- **WHEN** a stream has a full buffer and the control link has room
- **THEN** one io-task round emits at most one frame per stream and still services the REPL, the control link's input and the DAP channel in that round

### Requirement: A stream owns one fixed buffer

Each stream SHALL own one buffer of a fixed size chosen at build time; when it is
full the source's data is dropped as `control-link`'s stream frames requirement
states.

#### Scenario: A full buffer drops

- **WHEN** a stream's fixed buffer is full and its source yields more bytes
- **THEN** the bytes that do not fit are dropped and never emitted, and the buffer keeps what it held

### Requirement: Stream frames are emitted from the channel table

A control-endpoint channel's stream number SHALL come from the board's channel
table, and a stream SHALL emit frames only while its channel is open. The firmware
SHALL NOT emit a frame for a stream no table entry declares.

#### Scenario: A closed stream is silent

- **WHEN** a host closes an open stream and its source keeps producing bytes
- **THEN** the board emits no frame for that stream and the source's bytes are discarded

### Requirement: Stream traffic and request answers share the output

The board's output SHALL serialize whole frames: a stream frame, once begun,
SHALL complete before any other frame begins, and a response SHALL be written as
one whole frame between two stream frames. The io task SHALL alternate between
pending stream frames and pending responses so neither waits for the other to
drain. A stream frame SHALL NOT be written while the control link's output is
refusing whole outputs.

#### Scenario: A response is never split by a stream frame

- **WHEN** a `board.describe` response is being written while a stream frame is pending
- **THEN** the host receives the response as one contiguous run of bytes, then the stream frame as another

#### Scenario: A stream frame is never split by a response

- **WHEN** a stream frame is being written while a `ping` answer is pending
- **THEN** the host receives the stream frame as one contiguous run of bytes, then the answer as another

#### Scenario: A starved side still progresses

- **WHEN** stream data is pending and requests arrive continuously for several seconds
- **THEN** both stream frames and responses reach the host throughout
