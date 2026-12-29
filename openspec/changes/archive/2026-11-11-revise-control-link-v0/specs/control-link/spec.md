# Spec Delta

## MODIFIED Requirements

### Requirement: Canonical encoding

Two conforming encoders SHALL produce the same bytes for the same values: an
integer SHALL use the shortest form that holds it, and the keys of a map SHALL
appear in the order the requirement that defines that map lists its members. A key
SHALL NOT repeat.

#### Scenario: Integers use their shortest form

- **WHEN** a value such as `uptime` fits in one byte
- **THEN** it is written in that one byte, not padded to a wider width

#### Scenario: Key order follows this specification

- **WHEN** either end encodes a message
- **THEN** its map keys appear in the order the message's fields are listed here, and an unknown key is omitted from what the encoder writes

#### Scenario: A key does not repeat

- **WHEN** a payload map carries the same key twice
- **THEN** the receiver fails it as `malformed-frame`

## ADDED Requirements

### Requirement: Frames

Every message SHALL travel in one frame: a `0x00` delimiter, the payload encoded
with Consistent Overhead Byte Stuffing, and a closing `0x00`. A frame, both
delimiters included, SHALL be at most 4096 bytes. The link SHALL carry nothing
outside a frame, and consecutive delimiters SHALL delimit an empty frame that is
ignored.

#### Scenario: A request travels in one frame

- **WHEN** a host sends a request
- **THEN** the endpoint receives `0x00`, the COBS-encoded CBOR payload, `0x00`, in that order, with no other byte between the delimiters

#### Scenario: Frame exceeds the size limit

- **WHEN** a frame, delimiters included, would exceed 4096 bytes
- **THEN** the receiver fails it as `malformed-frame` and does not accept a truncated or fragmented payload as the message

#### Scenario: Empty frames are ignored

- **WHEN** delimiters arrive with nothing between them
- **THEN** no frame is delivered and no response is sent

### Requirement: Message shapes

The payload SHALL be one of two shapes: a request `{"id","method","params"?}`
where an absent `params` means no arguments, or a response `{"id","result"}` or
`{"id","error":{"kind","message"}}`. A request `id` SHALL be an unsigned integer
from 1 to 2^32-1; `0` SHALL be reserved for a failure that cannot be correlated
with any request.

#### Scenario: A request is answered by one response

- **WHEN** a host sends a request with a usable `id`
- **THEN** it receives exactly one message carrying that same `id`, which is either a `result` or an `error`

#### Scenario: Request without arguments

- **WHEN** a request omits `params`
- **THEN** the method runs with no arguments, exactly as if an empty map had been sent

#### Scenario: Id zero is not a request id

- **WHEN** an incoming request carries `id` `0`
- **THEN** it is not treated as a correlatable request, and any answer carries `id` `0`

### Requirement: Response pairing

Each request SHALL receive exactly one response, and responses SHALL be sent in
the order their requests arrived. A host SHALL match a response to its request by
`id` alone.

#### Scenario: Responses follow arrival order

- **WHEN** a host sends two requests before reading any response
- **THEN** the responses arrive in the order the requests arrived, each carrying its request's `id`

### Requirement: Method set

Version 0 SHALL define exactly one request method, `ping`, which is answered with
one response, and no event. A request naming anything else, `diag` included, SHALL
fail as `unsupported-method`.

#### Scenario: Ping is answered

- **WHEN** a host sends a `ping` request
- **THEN** it receives one response whose `result` carries the fields of a ping result

#### Scenario: An unknown method is refused

- **WHEN** a request names a method this version does not define
- **THEN** the answer is `unsupported-method` carrying the request's `id`

#### Scenario: Diag is not a request method

- **WHEN** a host sends a request whose method is `diag`
- **THEN** the answer is `unsupported-method` carrying the request's `id`, because this version defines no method of that name

### Requirement: Ping result members

A `ping` result SHALL carry `protocol`, the protocol version as an unsigned
integer, `0` for this version; `firmware`, the firmware version string; `hw_id`,
the board serial as a text string of 16 uppercase hexadecimal digits, an
identifier rather than encoded binary data; `uptime`, milliseconds since reset as
an unsigned 64-bit integer that does not wrap, so a value of 2^32 or more is
encoded as an 8-byte integer; and `mp_runtime`, whose members `MP runtime
report` defines.

#### Scenario: Ping reports the board

- **WHEN** a host pings a board running this version
- **THEN** the result carries `protocol` `0`, the firmware version string, the board's 16-uppercase-hex-digit `hw_id`, its milliseconds-since-reset `uptime`, and `mp_runtime`

#### Scenario: A large uptime does not wrap

- **WHEN** the board has been up for 2^32 milliseconds or more
- **THEN** `uptime` keeps counting past that value, encoded as an 8-byte unsigned integer, and never wraps or saturates

### Requirement: MP runtime report

`mp_runtime` SHALL be a map of processor run-time counters whose only version-0
member is `heartbeat`, a 32-bit unsigned counter of the second core that counts up
from that core's start and wraps at 2^32. It SHALL be a map and not a bare integer
so that a later member, the second core's run state for example, joins without a
protocol version change, an unknown key being ignored.

#### Scenario: The counters name the second core's heartbeat

- **WHEN** a host receives a ping result from a board running this version
- **THEN** `mp_runtime` is a map carrying `heartbeat`, a 32-bit unsigned counter

#### Scenario: An unknown counter member is ignored

- **WHEN** a result carries a member of `mp_runtime` this version does not define
- **THEN** the result is read as if that member were absent, because the map is additive and an unknown key is ignored

### Requirement: Ping parameters

A `ping` request's `params`, when present, SHALL be a map, and a map means no
arguments whatever well-formed members it holds, an unknown key alone included.
Only a `params` that is not a map SHALL fail as `invalid-params`, carrying the
request's `id` and the message `params: expected a map`.

#### Scenario: A well-formed map is accepted whatever it holds

- **WHEN** a `ping` request carries `params` as a map with well-formed members
- **THEN** it is answered with a ping result, including when the map holds only keys this version does not define

#### Scenario: A params that is not a map is refused

- **WHEN** a `ping` request carries `params` that is not a map
- **THEN** the answer is `invalid-params` carrying the request's `id` and the message `params: expected a map`

### Requirement: Canonical vectors

`openspec/fixtures/control-link/` SHALL hold the canonical byte vectors
`ping.req.bin`, `pong.res.bin`, `error.res.bin` and the negative vector
`invalid-indefinite.bin`, generated from pinned values by `generate.py`. A vector
that carries a valid request or response SHALL be compared byte for byte, encoded
from its pinned values rather than captured from a live board; the negative vector
SHALL only be decoded. `generate.py --check` SHALL reproduce every file and print
its digest.

#### Scenario: Check reproduces the vectors

- **WHEN** `generate.py --check` runs in the fixtures directory
- **THEN** it exits successfully, reports no mismatch, and prints the digest of every vector

#### Scenario: Vectors pin the field values

- **WHEN** either end encodes the pinned request or response — a `ping` request with `id` `1` and no `params`; a `pong` response with `id` `1` and a result of `protocol` `0`, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime` 4296201863 and `mp_runtime` a map whose `heartbeat` is 4242; and the answer to a `ping` request with `id` `1` whose `params` is text instead of a map, an error response with `id` `1`, kind `invalid-params` and message `params: expected a map`
- **THEN** its bytes equal the fixture exactly, delimiters included

#### Scenario: The pinned uptime is past 2^32

- **WHEN** a vector encodes `uptime` 4296201863
- **THEN** the value is an 8-byte unsigned integer, so the vector pins the wide form rather than a wrapping one

#### Scenario: The negative vector is rejected

- **WHEN** either end decodes `invalid-indefinite.bin`, whose payload is the `ping` request with its `method` sent as an indefinite-length text string
- **THEN** it fails the payload as `malformed-frame`, because the vector uses an indefinite-length form

#### Scenario: The fixture version is a literal

- **WHEN** a check encodes `pong.res.bin`
- **THEN** it writes the literal `0.1.0+fixture`; the version-string convention constrains what a board reports, not the value a vector pins

## REMOVED Requirements

### Requirement: Frame framing

**Reason**: replaced by `Frames`; the scenario that framed diagnostic text is gone
with the `diag` event.

### Requirement: Message envelope

**Reason**: replaced by `Message shapes`; the event shape and its scenario are gone,
version 0 admitting only a request and a response.

### Requirement: Response pairing and order

**Reason**: replaced by `Response pairing`; the scenario that let an event interleave
with a pending request is gone with the event shape.

### Requirement: Version-0 method set

**Reason**: replaced by `Method set`; the scenario that named `diag` as an event is
gone, a `diag` request being an unknown method.

### Requirement: Ping result

**Reason**: replaced by `Ping result members` and `MP runtime report`, so each states
one behavior; `reset`, `core1_hb`, the uptime wrap and the unattributable reset cause
are gone.

### Requirement: Diag event data

**Reason**: version 0 sends no event, so a `diag` event has no data shape to describe
and no host to read it.

### Requirement: Canonical fixtures

**Reason**: replaced by `Canonical vectors`; the scenario that pinned the `diag` line
is gone with `diag.ev.bin`.
