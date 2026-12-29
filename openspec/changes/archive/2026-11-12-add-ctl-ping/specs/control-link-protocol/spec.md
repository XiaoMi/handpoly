# Spec Delta

## Purpose
Define the firmware side of the version-0 control-link message protocol: which
received bytes become one request, what the firmware answers and in what order,
how a bad frame or an unknown method is reported, and that answering does not
depend on the second core. The wire format — framing bytes, the method set, error
kinds, field names and their canonical byte vectors — is owned by the `hand`
repository's `control-link` capability and is referenced here, never restated.

## ADDED Requirements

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

A frame of at most 4096 bytes, delimiters included, SHALL be accepted; one that
would exceed that limit SHALL be discarded up to and including its next
delimiter, and SHALL be answered once with `malformed-frame` carrying `id` 0. No
part of it SHALL be decoded as a request, and the discard SHALL NOT be repeated
per discarded fragment.

#### Scenario: A frame at the limit
- **WHEN** a frame of exactly 4096 bytes, delimiters included, arrives
- **THEN** it is decoded as a request and not reported as malformed

#### Scenario: A frame over the limit
- **WHEN** a frame of 4097 or more bytes, delimiters included, arrives
- **THEN** the firmware answers once with `malformed-frame` and `id` 0, and decodes nothing from those bytes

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
that is stalled or hung SHALL NOT delay or prevent an answer.

#### Scenario: A hung second core still gets answers
- **WHEN** the second core stops running and a host pings the board
- **THEN** the answer is written

### Requirement: An error leaves the link usable

After any error response the firmware SHALL resynchronise on the next delimiter
and handle the following frame normally, without a reset, a reconnect or a
special host action.

#### Scenario: A good frame after a bad one
- **WHEN** a malformed frame is answered and then a well-formed request arrives
- **THEN** the request is answered normally on the same link

### Requirement: The canonical vectors are reproduced

The firmware's own encoder SHALL produce the canonical response vectors of the
`hand` repository's `control-link` capability exactly, delimiters included — it
sends no requests, so `ping.req.bin` is a decoder fixture on this side — and its
decoder SHALL accept the canonical request vector and reject the negative vector
as `malformed-frame`. Those files SHALL be read in place from the `hand`
repository: this repository SHALL keep no copy and no snapshot of them.

#### Scenario: The response vector matches
- **WHEN** the firmware encodes a ping result from the pinned values, including an `uptime` past 2^32
- **THEN** its bytes equal `pong.res.bin`

#### Scenario: The error vector matches
- **WHEN** the firmware answers a `ping` whose `params` is text
- **THEN** its bytes equal `error.res.bin`

#### Scenario: The request vector decodes
- **WHEN** the firmware decodes `ping.req.bin`
- **THEN** it reads `id` 1, method `ping` and no `params`, and answers with the result for that id

#### Scenario: The negative vector is rejected
- **WHEN** the firmware decodes `invalid-indefinite.bin`, whose payload uses an indefinite-length form
- **THEN** it reports `malformed-frame` instead of a request
