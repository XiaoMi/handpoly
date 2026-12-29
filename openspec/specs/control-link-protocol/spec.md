# control-link-protocol Specification

## Purpose
Define the firmware side of the version-0 control-link message protocol: which
received bytes become one request, what the firmware answers and in what order,
how a bad frame or an unknown method is reported, and that answering does not
depend on the second core except for a request that writes flash and must stop it.
The wire format — framing bytes, the method set, error
kinds, field names and their canonical byte vectors — is owned by this
repository's `control-link` capability and is referenced here, never restated.

## Requirements

### Requirement: Received bytes are consumed as frames

The control link's received bytes SHALL have exactly one consumer, which reads
them on every io-task round, so a host's request is decoded instead of being
buffered and dropped. The consumer SHALL treat the input as a sequence of frames
delimited by the wire format's delimiter and SHALL answer nothing for the bytes
between two adjacent delimiters, because that is an empty frame.

#### Scenario: A request is answered
- **WHEN** a host writes one complete request frame to the control link
- **THEN** the received bytes are read, the frame is decoded, and one response is written for it

#### Scenario: An empty frame is silent
- **WHEN** only delimiters arrive, with nothing between them
- **THEN** no response is written and the link stays ready for the next frame

#### Scenario: Bytes are not left buffered
- **WHEN** the io task runs while a host has written a complete frame
- **THEN** that frame's bytes are consumed in that round, so the next request cannot find the buffer still full

### Requirement: Frame assembly survives reads

A frame SHALL be assembled across reads and io-task rounds until its closing
delimiter arrives: a request SHALL be decoded only from a complete frame, never
from a fragment, and the bytes of two frames SHALL NOT be mixed.

#### Scenario: A frame split across reads
- **WHEN** one frame arrives in pieces, with an io-task round between them
- **THEN** exactly one request is decoded, from the joined pieces

#### Scenario: Two frames in one read
- **WHEN** two complete frames arrive in one read
- **THEN** two requests are decoded, in the order they arrived

### Requirement: Oversize frames are discarded

A frame of at most 4608 bytes, delimiters included, SHALL be accepted; one that
would exceed that limit SHALL be discarded up to and including its next
delimiter, and SHALL be answered once with `malformed-frame` carrying `id` 0. No
part of it SHALL be decoded as a request, and the discard SHALL NOT be repeated
per discarded fragment.

#### Scenario: A frame at the limit
- **WHEN** a frame of exactly 4608 bytes, delimiters included, arrives
- **THEN** it is decoded as a request and not reported as malformed

#### Scenario: A frame over the limit
- **WHEN** a frame of 4609 or more bytes, delimiters included, arrives
- **THEN** the firmware answers once with `malformed-frame` and `id` 0, and decodes nothing from those bytes

#### Scenario: A frame at the limit is not a malformed frame
- **WHEN** a well-formed 4608-byte frame names a method this firmware does not implement
- **THEN** the answer is `unsupported-method`, which proves the frame was accepted and decoded

#### Scenario: An oversize frame arrives in pieces
- **WHEN** an oversize frame is delivered over several reads
- **THEN** exactly one `malformed-frame` is written for it

#### Scenario: The next frame is unaffected
- **WHEN** an oversize frame is followed by a well-formed request
- **THEN** that request is answered normally

### Requirement: A gap left by the transport is answered, not decoded

The transport drops received bytes that do not fit and counts them, keeping the
oldest bytes, so the bytes that did arrive are intact and SHALL be decoded
normally. When the input runs dry with that counter advanced, the firmware SHALL
answer `malformed-frame` with `id` 0 once and discard arriving bytes up to and
including the next delimiter — unless a discard is already running for that
stretch, in which case that discard's single answer already covers it.

#### Scenario: Dropped bytes are not decoded as a request
- **WHEN** received bytes are dropped between two parts of one frame
- **THEN** that frame is answered as `malformed-frame` with `id` 0 and no request is executed from it

#### Scenario: Complete frames before the gap are still answered
- **WHEN** the retained bytes hold complete frames and the dropped bytes belong to a later frame
- **THEN** those complete frames are answered normally and only the damaged frame is reported

#### Scenario: The retained run ends on a delimiter
- **WHEN** the retained bytes end exactly at a delimiter and the counter advanced
- **THEN** the answer is one `malformed-frame` with `id` 0 and the following bytes, up to the next delimiter, are discarded rather than decoded

### Requirement: One answer covers one damaged stretch

A damaged stretch SHALL receive exactly one answer: the gap answer when the gap
trigger fires outside a discard, otherwise the oversize frame's single answer at
the delimiter that closes it. A drop-counter advance counted before or during a
discard SHALL NOT produce a further answer, because the counter is not positional
and the advance belongs to the same stretch.

#### Scenario: A second advance during the discard
- **WHEN** the counter advances again before the delimiter that ends the discard
- **THEN** no second `malformed-frame` is written for the same damaged stretch

#### Scenario: A gap during an oversize discard
- **WHEN** the drop counter advances while an oversize frame is still being discarded
- **THEN** the oversize frame receives exactly one `malformed-frame`, not two

#### Scenario: An advance counted before the discard began
- **WHEN** the same overrunning burst advances the counter and then leaves a retained prefix that passes the size limit
- **THEN** the frame receives one `malformed-frame` at its delimiter and no gap answer is added

#### Scenario: The link recovers after a gap
- **WHEN** a well-formed request arrives after the gap has been answered and the discard has ended
- **THEN** it is answered normally

### Requirement: Ping reports the board

A `ping` request SHALL be answered with the version-0 ping result: `protocol` as
the protocol version this firmware implements, `firmware` as the build's version
string unchanged, `hw_id` as the board's serial, `uptime` as milliseconds since
reset, and `mp_runtime` as a map carrying `heartbeat`.

#### Scenario: The report carries the board's values
- **WHEN** a host sends a `ping` request
- **THEN** the answer's `result` carries the protocol version, the build's version string, the board serial, the elapsed milliseconds and a `mp_runtime` map with a `heartbeat`

#### Scenario: Values come from the build and the board
- **WHEN** the firmware composes a ping result
- **THEN** `firmware` is the build's version string byte for byte, and `hw_id` is the board serial the device reports elsewhere

### Requirement: Uptime counts in 64 bits

`uptime` SHALL be a millisecond count that never wraps or saturates: a value of
2^32 milliseconds or more SHALL be reported in the wider encoding the wire format
defines for it.

#### Scenario: A long uptime does not wrap
- **WHEN** the board has been up for 2^32 milliseconds or more and is pinged
- **THEN** `uptime` keeps counting and is encoded in 8 bytes

### Requirement: Heartbeat comes from the second core

`mp_runtime.heartbeat` SHALL be the 32-bit counter the second core publishes,
reported as that core last published it, so a host can see that core's progress
from outside.

#### Scenario: A stalled second core is visible
- **WHEN** the second core's heartbeat stops advancing and a host pings the board
- **THEN** the answer is written and its `heartbeat` holds the last value that core published

### Requirement: A request is correlated by its id

A payload SHALL be answered with a correlatable `id` only when it is one map of
the permitted CBOR subset whose `id` member is an unsigned integer from 1 to
2^32-1. Keys this version does not define SHALL be ignored, so a request carrying
them is answered as if they were absent.

#### Scenario: An undefined key is ignored
- **WHEN** a well-formed request carries a key this version does not define
- **THEN** the request is answered as if that key were absent

#### Scenario: No usable id
- **WHEN** a payload has no `id`, or an `id` that is not an unsigned integer in 1..2^32-1
- **THEN** the answer is `malformed-frame` with `id` 0

### Requirement: An unanswerable payload answers with id zero

A payload that is not a map, a payload the decoder rejects — an indefinite-length
form, a tag, a floating-point value, or a second item after the first — and a
frame that fails its unstuffing SHALL be answered with `malformed-frame` and
`id` 0.

A payload nested deeper than the codec's limit, currently 15 levels, SHALL be
answered the same way: it cannot be traversed, so no member of it can be
interpreted.

#### Scenario: A payload that is not a map
- **WHEN** the payload is well-formed CBOR but not a map
- **THEN** the answer is `malformed-frame` with `id` 0

#### Scenario: A frame that does not unstuff
- **WHEN** a frame's payload ends before its COBS code bytes say it should
- **THEN** the answer is `malformed-frame` with `id` 0

#### Scenario: A payload the decoder rejects
- **WHEN** a payload uses an indefinite-length form, a tag or a float, or holds a second item after the first
- **THEN** the answer is `malformed-frame` with `id` 0

#### Scenario: A payload nested past the codec's limit
- **WHEN** a payload nests 15 levels deeper than the codec traverses
- **THEN** the answer is `malformed-frame` with `id` 0, not a result that ignored the buried value

### Requirement: A repeated key is a malformed frame

A repeated key in one of the maps this version defines — the envelope and
`params` — SHALL be answered with `malformed-frame` and `id` 0, and this check
SHALL run before any interpretation of `method` or `params`. A map held as the
value of an undefined member SHALL NOT be walked, because this version gives that
member no meaning.

#### Scenario: A repeated key
- **WHEN** the envelope map or the `params` map carries any key twice, `id` included
- **THEN** the answer is `malformed-frame` with `id` 0, even when the payload's `id` is otherwise usable

#### Scenario: A map inside params is not walked
- **WHEN** a `ping` request carries `params` as a map one of whose undefined members holds a map with a repeated key
- **THEN** the request is answered with a ping result, because this version gives that member no meaning

### Requirement: A member of the wrong type is a parameter error

Once a payload has passed the checks above and its `id` is usable, a missing
`method`, or a `method` that is not a text string, SHALL be answered with
`invalid-params` carrying that `id` and a message of the firmware's own, never as
a malformed frame: the wire format requires a member of the wrong type to be
reported as a parameter error, and the request can still be correlated.

#### Scenario: Method missing or not text
- **WHEN** a payload carries a usable `id` but no `method`, or a `method` that is not a text string
- **THEN** the answer is `invalid-params` carrying that `id`

#### Scenario: A malformed envelope is not this case
- **WHEN** a payload has no usable `id` at all
- **THEN** the answer stays `malformed-frame` with `id` 0

### Requirement: An unknown method is refused

A well-formed request naming a method this firmware does not implement, `diag`
included, SHALL be answered with `unsupported-method` carrying the request's
`id`.

#### Scenario: An unknown method is refused
- **WHEN** a request names a method this firmware does not implement
- **THEN** the answer is `unsupported-method` carrying the request's `id`

#### Scenario: Diag is an unknown method
- **WHEN** a request names `diag`
- **THEN** the answer is `unsupported-method` carrying the request's `id`

### Requirement: Ping parameters are checked

A `ping` request that reached the method table, whose `params` is present and is
not a map, SHALL be answered with `invalid-params` carrying the request's `id` and
the wire format's fixed message for that case. A `params` that is a map — including one holding only keys this
version does not define — SHALL run the method with no arguments.

#### Scenario: Params that is not a map
- **WHEN** a `ping` request carries a `params` of any other type
- **THEN** the answer is `invalid-params` with the request's `id` and the fixed message, byte for byte

#### Scenario: Params that is a map
- **WHEN** a `ping` request carries `params` as a map, empty or holding only undefined keys
- **THEN** it is answered with a ping result

### Requirement: One response per request, in arrival order

Each request SHALL be answered by exactly one response, and responses SHALL be
written in the order their requests arrived. A response SHALL be written as one
whole frame in a single write operation, so neither other traffic nor a later
response can appear inside it.

#### Scenario: Two requests before any response
- **WHEN** two requests arrive before the host reads anything
- **THEN** the two responses are written in arrival order, each a whole frame

#### Scenario: A response is not interleaved
- **WHEN** a response is written while other output is queued
- **THEN** the host receives the response as one contiguous run of bytes

### Requirement: Answering does not depend on the second core

Every answer SHALL be produced in core 0's io task, from values that task can read
without entering the virtual machine or waiting on the second core. A second core
that is stalled or hung SHALL NOT delay or prevent an answer, except for an answer
whose request writes flash, which stops the second core first and gives up within a
bounded wait.

#### Scenario: A hung second core still gets answers
- **WHEN** the second core stops running and a host pings the board
- **THEN** the answer is written

#### Scenario: A write's bounded wait
- **WHEN** a request writes flash, so its answer waits for the second core to acknowledge a stop
- **THEN** no phase waits more than 100 ms, no handshake more than 200 ms, a request makes at most three handshakes, and a phase that does not come is answered `store-full` naming the address with nothing published

### Requirement: An error leaves the link usable

After any error response the firmware SHALL resynchronise on the next delimiter
and handle the following frame normally, without a reset, a reconnect or a
special host action.

#### Scenario: A good frame after a bad one
- **WHEN** a malformed frame is answered and then a well-formed request arrives
- **THEN** the request is answered normally on the same link

### Requirement: The canonical vectors are reproduced

The firmware's own encoder SHALL produce this repository's canonical control-link response vectors exactly, delimiters included — it sends no requests, so `ping.req.bin` and `stream-open.req.bin` are decoder fixtures — and its decoder SHALL accept the canonical request vectors and reject the negative vector as `malformed-frame`. Vectors SHALL be generated from `scripts/generate-control-link-fixtures.py` into the CMake build directory; no committed binary fixture or copy SHALL be kept.

#### Scenario: The response vector matches

- **WHEN** the firmware encodes a ping result from the pinned values, including an `uptime` past 2^32
- **THEN** its bytes equal `pong.res.bin`

#### Scenario: The board description vector matches

- **WHEN** the firmware encodes a board description from the pinned values, including its `refused` list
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

### Requirement: The file methods are dispatched

A request whose `method` is `fs.put`, `fs.get`, `fs.list` or `fs.remove` SHALL
reach the file-store handler and SHALL NOT be answered `unsupported-method`. Every
other method this firmware does not implement SHALL keep answering
`unsupported-method`.

#### Scenario: A file request reaches the store

- **WHEN** a request names `fs.list` with no parameters
- **THEN** its answer is a result carrying `entries`, not `unsupported-method`

#### Scenario: An unimplemented method still refuses

- **WHEN** a request names a method outside this firmware's set
- **THEN** the answer is `unsupported-method` with the request's id

### Requirement: A map key has one of three types

A key of a map this version walks — the envelope and `params` — SHALL be text, a
byte string or an integer. A key of another type there — `null`, a boolean, an
array, a map — SHALL make the frame `malformed-frame` with `id` 0 on its first
occurrence, whether the key is defined or not. A map this version does not walk is
not inspected at all, so a key type inside it decides nothing.

#### Scenario: A key of another type is a malformed frame

- **WHEN** a request carries `params` with a `null` key
- **THEN** the answer is `malformed-frame` with `id` 0, and no method runs

#### Scenario: The three key types are still ignored when undefined

- **WHEN** a request carries `params` with a text, a byte string and an integer key, none of them one this version defines
- **THEN** all three are ignored and the request is answered as if they were absent

### Requirement: A block's data is a byte string

A `fs.put` request's `data` SHALL be decoded as a byte string of at most 4096
bytes, and a `fs.get` result's `data` SHALL be written as a byte string. The
payload subset SHALL admit a byte string inside `params` for this purpose.

#### Scenario: A maximum block is decoded

- **WHEN** a request carries 4096 bytes of `data` inside `params`
- **THEN** it is decoded and its bytes reach the store unchanged

#### Scenario: A block larger than one sector is refused

- **WHEN** a request carries 4097 bytes of `data`
- **THEN** the answer is `invalid-params` and the store is not touched

### Requirement: A file request is checked before the store is touched

Parameters SHALL be validated in this order: the path against the wire format's
grammar, including that its bytes are valid UTF-8, then the numeric bounds, then the transfer's state in the store. A path
that violates the grammar SHALL be answered `path-invalid`; a numeric value out of
range or inconsistent with the transfer SHALL be answered `invalid-params`; a read
of a path that holds no published file SHALL be answered `path-unknown`. None of
these answers SHALL change what the store holds.

#### Scenario: A bad path never reaches the store

- **WHEN** a request carries `/product/../board/alias`
- **THEN** the answer is `path-invalid`, and no sector is erased, programmed or marked

#### Scenario: The path-invalid answer is the vector's bytes

- **WHEN** a request carrying the vector's own id 5 names `/product//alias`
- **THEN** the answer is the wire format's `path-invalid.res.bin` frame byte for byte, so its message names the path and the rule it broke

#### Scenario: A refused number changes nothing

- **WHEN** a `fs.get` request asks for `len` 4097, or a `fs.put` block arrives out of order
- **THEN** the answer is `invalid-params` and no store state changes

#### Scenario: Reading an absent path

- **WHEN** a `fs.get` request names a path with no published file
- **THEN** the answer is `path-unknown`

### Requirement: A result is written only after its write completed

A `fs.put` result SHALL be written after the block's bytes are in flash and the
catalog state that follows from them is recorded, so a host that receives
`complete` true holds a published file on the board.

#### Scenario: Complete means durable

- **WHEN** a host receives `complete` true for a transfer's last block
- **THEN** the file is readable at the declared size before the next request is answered

#### Scenario: A block the store cannot write is answered, not reported as written

- **WHEN** the store cannot write a block's sectors
- **THEN** the answer is `store-full` with a message naming the address, and it carries no `next_offset`

### Requirement: A block-sized answer fits the output arena

A `fs.get` answer carrying 4096 data bytes SHALL be queued whole in the output
arena, so the host never receives a truncated block for a request the firmware
accepted.

#### Scenario: One maximum block is answered whole

- **WHEN** a `fs.get` request reads 4096 bytes of a published file
- **THEN** the answer is one frame of at most 4608 bytes and carries all 4096 bytes

#### Scenario: A listing cannot overflow the arena

- **WHEN** `fs.list` answers with every entry the store holds
- **THEN** the answer is one frame of at most 4608 bytes, because the store's sixteen entries and 128-byte paths cannot exceed it

### Requirement: A file request is answered inside the exchange budget

A request that erases flash SHALL still be answered within the one-second exchange
budget of the wire format, so a host does not see a timeout where a slow write
happened.

#### Scenario: A block that erases still answers in time

- **WHEN** a `fs.put` block arrives for a sector that must be erased first
- **THEN** its answer is written before the exchange budget of one second expires

#### Scenario: The session continues after a slow write

- **WHEN** a put block's answer has been written after an erase
- **THEN** the next request on the same session is answered normally, with its own id

### Requirement: The board description method is dispatched

A request whose `method` is `board.describe` SHALL reach the board's description
handler and SHALL NOT be answered `unsupported-method`. The answer SHALL carry the
board's identifier, its channel declarations and its `refused` list, and SHALL be
produced without the second core.

#### Scenario: A description request reaches the handler

- **WHEN** a request names `board.describe` with no parameters
- **THEN** its answer is a result carrying `board`, `channels` and `refused`, not `unsupported-method`

#### Scenario: The answer does not wait for the second core

- **WHEN** the second core is not answering and a `board.describe` request arrives
- **THEN** the request is answered from the channel table the board built at boot, without waiting for the second core

#### Scenario: The answer includes refusals

- **WHEN** the board's package declares a carrier the board refused at boot
- **THEN** the answer's `refused` list carries that carrier and its reason, and `channels` does not declare it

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

### Requirement: Firmware vector checks are an explicit test target

The firmware build SHALL provide an explicit aggregate target `hand-test` that generates the control-link fixtures into the CMake build directory, then compiles and runs both existing host-side checkers (`ctl_proto_vector_check.c` and `ctl_proto_stream_vector_check.c`) against that directory. The normal `hand-fw` build SHALL NOT depend on `hand-test`, invoke Python, or generate fixture files.

#### Scenario: Normal firmware build generates no fixtures

- **WHEN** `cmake -S firmware -B build && cmake --build build -j` runs without Python or `hand-test`
- **THEN** only `hand-fw` is built, no fixture generator is invoked, no generated fixture file appears and the vector checkers are neither compiled nor run

#### Scenario: hand-test runs both checkers

- **WHEN** `cmake --build build --target hand-test` runs
- **THEN** the control-link fixtures are generated into the CMake build directory, and both host-side checkers compile and run against that generated directory

#### Scenario: Either checker fails the target

- **WHEN** either vector checker reports a mismatch against the generated directory
- **THEN** the `hand-test` target fails

#### Scenario: hand-fw does not depend on the test target

- **WHEN** the `hand-fw` target is built
- **THEN** `hand-fw` has no build dependency on `hand-test` or either vector checker
### Requirement: The board declares the REPL as a control stream

Each board's channel table SHALL declare the channel `repl:0` with transport
`uart` and a `control` endpoint naming stream `0`, and no other entry of the
table SHALL name stream `0`. The board SHALL NOT expose a REPL USB interface:
the REPL's bytes travel the control link as that table entry's stream, and the
description the firmware answers carries the declaration beside the board's
other channels.

#### Scenario: The description declares the REPL channel

- **WHEN** a host asks a board built from either target for its description
- **THEN** the answer's `channels` carries `repl:0` of transport `uart` with an endpoint of `type` `control` and `stream` `0`, and no other declaration names stream `0`

#### Scenario: No REPL USB interface enumerates

- **WHEN** a host enumerates the board's USB interfaces
- **THEN** none of them is a REPL CDC interface, and the REPL is reachable only through the control link's `repl:0` stream

### Requirement: The REPL stream moves the VM's bytes

The `repl:0` stream's source SHALL be the bytes the MicroPython runtime prints
and its sink the bytes the runtime reads: while the stream is open, printed
bytes are buffered in the stream's own fixed buffer and emitted as `stream.data`
frames in order, and the data of `stream.write` frames reaches the runtime's
input in the order the frames arrived. The runtime SHALL keep running whatever
the host does with the stream.

#### Scenario: Printed bytes flow out

- **WHEN** the runtime prints its boot banner while the stream is open
- **THEN** the bytes reach the host as one or more `stream.data` frames for stream `0`, in print order

#### Scenario: Written bytes flow in

- **WHEN** a host sends `stream.write` frames of data to stream `0` while the runtime reads
- **THEN** the runtime reads those bytes in the order the frames carried them

### Requirement: The REPL stream's settings are accepted and have no effect

A `stream.configure` for the `repl:0` stream SHALL run the same member, type and
value checks as any `uart` stream, SHALL be answered with the normal empty
result, and SHALL change nothing, because the REPL has no line coding to apply.
A `stream.open` for it SHALL answer `transport` `uart` and `frames` `bytes` like
any byte stream.

#### Scenario: Settings are accepted and change nothing

- **WHEN** a host sends `stream.configure` for stream `0` whose members are the transport's and in range
- **THEN** the answer is the normal empty result and the REPL is unaffected

#### Scenario: A member out of range is still refused

- **WHEN** a host sends `stream.configure` for stream `0` whose `data_bits` is `9`
- **THEN** the answer is `invalid-params` naming `data_bits`, exactly as for any other stream

### Requirement: A closed or unattended REPL stream drops output

While the `repl:0` stream is closed, or no host is attached to the control link,
the bytes the runtime prints SHALL be dropped behind a bounded amount of
staging, SHALL NOT be counted or reported, and SHALL NOT be replayed: a stream
opened later delivers only what the runtime prints from that moment.

#### Scenario: Output while closed is not replayed

- **WHEN** the runtime prints while the stream is closed and a host opens the stream afterwards
- **THEN** the host receives none of those bytes, and the frames that follow carry only later output

#### Scenario: The REPL keeps running with no host

- **WHEN** no host is attached to the control link and the runtime soft-resets and prints its banner
- **THEN** the bytes are dropped and the runtime continues at its prompt
