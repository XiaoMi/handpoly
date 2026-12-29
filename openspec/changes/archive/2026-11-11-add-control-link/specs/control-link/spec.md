# Spec Delta

## Purpose

Defines the wire protocol between a host and a board over the board's control-link
endpoint: framing, payload encoding, message envelope, the version-0 method set,
error kinds, the firmware version string, and the canonical byte vectors that pin
it, so host and firmware are built against one contract with one owner.

## ADDED Requirements

### Requirement: Frame framing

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

#### Scenario: Diagnostic text is framed

- **WHEN** the board has a diagnostic line to report
- **THEN** it is sent as a `diag` event inside a frame, and no text appears on the link outside a frame

### Requirement: Payload encoding subset

The payload SHALL be exactly one CBOR data item using definite lengths only, with
no indefinite-length string, array or map, no break, no tag and no floating-point
value. Permitted values SHALL be integers, byte strings, text strings, arrays,
maps, `false`, `true` and `null`. A binary value SHALL be a CBOR byte string,
never base64 or hexadecimal text.

#### Scenario: A definite-length payload is accepted

- **WHEN** the payload is one CBOR item built only from the permitted values and definite lengths
- **THEN** the receiver decodes it

#### Scenario: An indefinite-length form is rejected

- **WHEN** the payload uses an indefinite-length string, array or map, or a break
- **THEN** the receiver fails it as `malformed-frame`

#### Scenario: A banned item type is rejected

- **WHEN** the payload uses a tag or a floating-point value
- **THEN** the receiver fails it as `malformed-frame`

#### Scenario: Binary data is a byte string

- **WHEN** a member that carries binary data is sent as base64 or hexadecimal text
- **THEN** it is rejected as `invalid-params`, because a binary value is a CBOR byte string

### Requirement: Canonical encoding

Two conforming encoders SHALL produce the same bytes for the same values: an
integer SHALL use the shortest form that holds it, and the keys of a map SHALL
appear in the order the requirement that defines that map lists its members. A key
SHALL NOT repeat.

#### Scenario: Integers use their shortest form

- **WHEN** a value such as `uptime_ms` fits in one byte
- **THEN** it is written in that one byte, not padded to a wider width

#### Scenario: Key order follows this specification

- **WHEN** either end encodes a message
- **THEN** its map keys appear in the order the message's fields are listed here, and an unknown key is omitted from what the encoder writes

#### Scenario: A key does not repeat

- **WHEN** a payload map carries the same key twice
- **THEN** the receiver fails it as `malformed-frame`

### Requirement: Unknown and missing map members

Map keys this version does not define SHALL be ignored at every level of the
payload. A missing member the method requires, or a member of the wrong type,
SHALL fail as `invalid-params` and SHALL NOT be reported as a malformed frame.

#### Scenario: An unknown key is ignored

- **WHEN** a request or result carries a map key this version does not define
- **THEN** the message is handled as if the key were absent

#### Scenario: A required member is missing

- **WHEN** a request lacks a member the method requires, or carries one of the wrong type
- **THEN** the answer is `invalid-params` carrying the request's `id`

### Requirement: Message envelope

The payload SHALL be one of three shapes: a request `{"id","method","params"?}`
where an absent `params` means no arguments, a response `{"id","result"}` or
`{"id","error":{"kind","message"}}`, and an event `{"event","data"}` carrying no
`id`. A request `id` SHALL be an unsigned integer from 1 to 2^32-1; `0` SHALL be
reserved for a failure that cannot be correlated with any request.

#### Scenario: A request is answered by one response

- **WHEN** a host sends a request with a usable `id`
- **THEN** it receives exactly one message carrying that same `id`, which is either a `result` or an `error`

#### Scenario: Request without arguments

- **WHEN** a request omits `params`
- **THEN** the method runs with no arguments, exactly as if an empty map had been sent

#### Scenario: Events carry no id

- **WHEN** the board sends an event
- **THEN** the message carries `event` and `data` and no `id`, and no host waits for a response to it

#### Scenario: Id zero is not a request id

- **WHEN** an incoming request carries `id` `0`
- **THEN** it is not treated as a correlatable request, and any answer carries `id` `0`

### Requirement: Response pairing and order

Each request SHALL receive exactly one response, and responses SHALL be sent in
the order their requests arrived. Events MAY interleave with responses at any
point. A host SHALL match a response to its request by `id` alone.

#### Scenario: Responses follow arrival order

- **WHEN** a host sends two requests before reading any response
- **THEN** the responses arrive in the order the requests arrived, each carrying its request's `id`

#### Scenario: An event interleaves with a pending request

- **WHEN** an event is sent while a request is still unanswered
- **THEN** the host ignores it for correlation and still matches the later response by its `id`

### Requirement: Version-0 method set

Version 0 SHALL define exactly one request method, `ping`, which is answered with
one response, and one event name, `diag`, which the board sends and never answers.
A request naming anything else, `diag` included, SHALL fail as
`unsupported-method`.

#### Scenario: Ping is answered

- **WHEN** a host sends a `ping` request
- **THEN** it receives one response whose `result` carries the fields of a ping result

#### Scenario: An unknown method is refused

- **WHEN** a request names a method this version does not define
- **THEN** the answer is `unsupported-method` carrying the request's `id`

#### Scenario: Diag is not a request method

- **WHEN** a host sends a request whose method is `diag`
- **THEN** the answer is `unsupported-method`, because `diag` is an event name and no request carries it

#### Scenario: Diag is only an event

- **WHEN** the board reports a diagnostic line
- **THEN** it arrives as a `diag` event, never as the response to a request

### Requirement: Ping result

A `ping` result SHALL carry `protocol`, the protocol version as an unsigned
integer, `0` for this version; `firmware`, the firmware version string; `hw_id`,
the board serial as a text string of 16 uppercase hexadecimal digits, an
identifier rather than encoded binary data; `uptime_ms`, milliseconds since reset,
wrapping at 2^32; `reset`, one of `power-on`, `run-pin`, `software`, `watchdog`,
`brown-out` and `unknown`; and `core1_hb`, a free-running counter of the second
core, wrapping at 2^32.

#### Scenario: Ping reports the board

- **WHEN** a host pings a board running this version
- **THEN** the result carries `protocol` `0`, the firmware version string, the board's 16-uppercase-hex-digit `hw_id`, its uptime in milliseconds, one of the six reset causes, and the core1 counter

#### Scenario: Uptime wraps

- **WHEN** the board has been up for more than 2^32 milliseconds
- **THEN** `uptime_ms` continues from `0` instead of overflowing or failing

#### Scenario: An unknown reset cause is reported as unknown

- **WHEN** the board cannot attribute its last reset to one of the five known causes
- **THEN** `reset` is `unknown`

### Requirement: Diag event data

A `diag` event's `data` SHALL be one human-readable text line with no trailing
newline, for example `[core1] hb=4242 rx=0 rxdrop=0 drop=0 c0v=0 stk=2048`. `diag`
SHALL NOT be a machine interface: no host SHALL parse it for state, and state a
host needs SHALL come from `ping` or another defined method.

#### Scenario: Diag data is a single line

- **WHEN** the board sends a `diag` event
- **THEN** `data` is one line of text with no trailing newline

#### Scenario: Diag wording is not a contract

- **WHEN** the firmware changes the wording or the fields of a `diag` line
- **THEN** no host behaviour changes, because no host derives state from it

### Requirement: Error kinds

The error kinds SHALL be exactly `unsupported-method`, `invalid-params` and
`malformed-frame`, and an error SHALL carry a human-readable `message`. An error
SHALL NOT end the link: the receiver resynchronises on the next delimiter and
handles the next frame normally.

#### Scenario: No other error kind exists

- **WHEN** a request fails
- **THEN** its `kind` is one of the three, and an error carries a human-readable `message`

#### Scenario: An error leaves the link usable

- **WHEN** any error has been sent
- **THEN** the next well-formed frame is handled normally on the same link

### Requirement: Malformed frames

`malformed-frame` SHALL cover a frame over the size limit, a COBS error, a payload
that is not one well-formed CBOR item of the permitted subset, a payload that is
not a map, and a request without a usable `id`. An empty frame is not such a
payload, because it is ignored before parsing.

#### Scenario: A malformed frame is answered with id zero

- **WHEN** a frame fails COBS decoding, exceeds the size limit, or carries a payload that is not a well-formed permitted CBOR map
- **THEN** the answer is `malformed-frame` with `id` `0`

#### Scenario: A request without an id

- **WHEN** a request carries no usable `id`
- **THEN** it is a `malformed-frame` answered with `id` `0`, because no other id could correlate the answer

### Requirement: No per-frame checksum

The protocol SHALL define no per-frame checksum, because the USB transport already
carries its own. A value that does not fit one frame SHALL NOT be split by the
framing layer, and version 0 SHALL define no method that carries one. The
mechanism reserved for a later version is an ordered chunk stream inside one
method with a single CRC32 over the whole object, not redundancy in every frame.

#### Scenario: Framing never fragments

- **WHEN** a value does not fit in one frame
- **THEN** the framing layer reports `malformed-frame` and never splits the value across frames

#### Scenario: Version 0 has no chunked transfer

- **WHEN** a host asks for a value that would need a chunk stream
- **THEN** the request fails as `unsupported-method`, because version 0 defines no such method

### Requirement: Firmware version string

The `firmware` string SHALL be `git describe --tags --dirty` output when a
reachable tag exists. With no reachable tag it SHALL be `0.1.0+<sha>` where
`<sha>` is 7 lowercase hexadecimal digits of the commit, with `-dirty` appended
when the worktree was dirty at build time.

#### Scenario: A tagged build

- **WHEN** the firmware is built from a commit reachable from a tag
- **THEN** `firmware` is that tag, with `-dirty` appended if the worktree was dirty

#### Scenario: A build without a tag

- **WHEN** the firmware is built from a commit no tag reaches
- **THEN** `firmware` is `0.1.0+` followed by 7 lowercase hexadecimal digits of the commit, with `-dirty` appended if the worktree was dirty

### Requirement: Canonical fixtures

`openspec/fixtures/control-link/` SHALL hold the canonical byte vectors
`ping.req.bin`, `pong.res.bin`, `diag.ev.bin`, `error.res.bin` and the negative
vector `invalid-indefinite.bin`, generated from pinned values by `generate.py`.
A vector that carries a valid request or response SHALL be compared byte for byte,
encoded from its pinned values rather than captured from a live board; the negative
vector SHALL only be decoded. `generate.py --check` SHALL reproduce every file and
print its digest.

#### Scenario: Check reproduces the vectors

- **WHEN** `generate.py --check` runs in the fixtures directory
- **THEN** it exits successfully, reports no mismatch, and prints the digest of every vector

#### Scenario: Vectors pin the field values

- **WHEN** either end encodes the pinned request or response — a `ping` request with `id` `1` and no `params`; a `pong` response with `id` `1` and a result of `protocol` `0`, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime_ms` 1234567, `reset` `power-on` and `core1_hb` 4242; and the answer to a `ping` request with `id` `1` whose `params` is text instead of a map, an error response with `id` `1`, kind `invalid-params` and message `params: expected a map`
- **THEN** its bytes equal the fixture exactly, delimiters included

#### Scenario: The negative vector is rejected

- **WHEN** either end decodes `invalid-indefinite.bin`, whose payload is the `ping` request with its `method` sent as an indefinite-length text string
- **THEN** it fails the payload as `malformed-frame`, because the vector uses an indefinite-length form

#### Scenario: Diag pins one line, not a wording

- **WHEN** a host decodes `diag.ev.bin`, a `diag` event whose `data` is `[core1] hb=4242 rx=0 rxdrop=0 drop=0 c0v=0 stk=2048`
- **THEN** it reads that example line; the firmware is not bound to reproduce the wording and no byte comparison of `diag.ev.bin` applies to the board

#### Scenario: The fixture version is a literal

- **WHEN** a check encodes `pong.res.bin`
- **THEN** it writes the literal `0.1.0+fixture`; the version-string convention constrains what a board reports, not the value a vector pins

### Requirement: Protocol ownership

The control-link definition and its canonical fixtures SHALL live only in this
repository: `openspec/specs/control-link/spec.md` is authoritative and
`openspec/fixtures/control-link/` holds the bytes. Firmware development and
integration read those two paths in place; there is no copy of the definition and
no snapshot of the fixtures to keep in step.

#### Scenario: The firmware side reads this repository

- **WHEN** firmware development or integration needs the protocol or the byte vectors
- **THEN** it reads them at the two authoritative paths, and no copy or snapshot step exists

#### Scenario: A fixture change reaches both ends

- **WHEN** a fixture here changes
- **THEN** the firmware side sees the new bytes by reading the same file, with nothing to re-sync

### Requirement: One authoritative copy

Copies under `openspec/changes/` SHALL be change deltas and their archives, never a
second home. A document here is current unless it is recorded
under `openspec/changes/archive/`, which is history. A current document describing
the protocol or the fixtures SHALL name the authoritative paths and SHALL NOT
describe a copy or snapshot kept elsewhere.

#### Scenario: These paths are the only home

- **WHEN** a current document here describes where the protocol or the fixtures live
- **THEN** it names the authoritative paths, and mentions no copy or snapshot elsewhere

#### Scenario: Archived text stays history

- **WHEN** an archived change under `openspec/changes/archive/` names the firmware repository as the owner
- **THEN** the ownership requirement is not breached, because archived text is history and not a current document
