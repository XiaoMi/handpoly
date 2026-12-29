# Control Link Specification

## Purpose

Defines the wire protocol between a host and a board over the board's control-link
endpoint: framing, payload encoding, message envelope, the version-0 method set,
error kinds, the firmware version string, and the canonical byte vectors that pin
it, so host and firmware are built against one contract with one owner.

## Requirements

### Requirement: Frames

Every message SHALL travel in one frame: a `0x00` delimiter, the payload encoded
with Consistent Overhead Byte Stuffing, and a closing `0x00`. A frame, both
delimiters included, SHALL be at most 4608 bytes. The link SHALL carry nothing
outside a frame, and consecutive delimiters SHALL delimit an empty frame that is
ignored.

#### Scenario: A request travels in one frame

- **WHEN** a host sends a request
- **THEN** the endpoint receives `0x00`, the COBS-encoded CBOR payload, `0x00`, in that order, with no other byte between the delimiters

#### Scenario: Frame exceeds the size limit

- **WHEN** a frame, delimiters included, would exceed 4608 bytes
- **THEN** the receiver fails it as `malformed-frame` and does not accept a truncated or fragmented payload as the message

#### Scenario: A block-sized payload fits

- **WHEN** a `fs.put` request carries 4096 data bytes and a path of 128 bytes, the longest the grammar allows
- **THEN** its frame stays within 4608 bytes, delimiters included, and is accepted

#### Scenario: Empty frames are ignored

- **WHEN** delimiters arrive with nothing between them
- **THEN** no frame is delivered and no response is sent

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

- **WHEN** a value such as `uptime` fits in one byte
- **THEN** it is written in that one byte, not padded to a wider width

#### Scenario: Key order follows this specification

- **WHEN** either end encodes a message
- **THEN** its map keys appear in the order the message's fields are listed here, and an unknown key is omitted from what the encoder writes

#### Scenario: A key does not repeat

- **WHEN** a payload map carries the same key twice
- **THEN** the receiver fails it as `malformed-frame`

### Requirement: Unknown and missing map members

A map key SHALL be text, a byte string or an integer. Keys this version does not
define SHALL be ignored at every level of the payload. A missing member the
method requires, or a member whose value has the wrong type, SHALL fail as
`invalid-params` and SHALL NOT be reported as a malformed frame.

#### Scenario: An unknown key is ignored

- **WHEN** a request or result carries a map key this version does not define
- **THEN** the message is handled as if the key were absent

#### Scenario: A key of another type is a malformed frame

- **WHEN** a map key is `null`, a boolean, an array or a map
- **THEN** the answer is `malformed-frame` with `id` 0, and the key is not ignored

#### Scenario: A required member is missing

- **WHEN** a request lacks a member the method requires, or carries one of the wrong type
- **THEN** the answer is `invalid-params` carrying the request's `id`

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

### Requirement: Host session

A host SHALL keep at most one request outstanding on a link, allocate request `id`s from `1`
upward, and never reuse an `id` on that link, so an abandoned request's late answer cannot be taken
for a later request's answer. It SHALL match an answer by `id` alone, so an answer carries no
sequence number and no session state of its own. A request without arguments SHALL omit `params`,
because an absent `params` means no arguments.

#### Scenario: A request is answered by its own id

- **WHEN** a host sends the first request on a link and the board answers it
- **THEN** that answer carries `id` `1` and completes that request

#### Scenario: Ids rise across a session

- **WHEN** a host sends two requests in turn on one link
- **THEN** they carry `id` `1` and `id` `2`, and each answer completes the request whose `id` it repeats

#### Scenario: A request without arguments omits params

- **WHEN** a host pings a board with no arguments, at `id` `1`
- **THEN** its frame is byte for byte the pinned `ping.req.bin` vector, carrying no `params`

### Requirement: Board port line settings

A host SHALL open the board port - the control-link port - at 115200
baud, eight data bits, no parity, one stop bit and no flow control, and SHALL keep those settings for as
long as the port is open. A capture port is not a board port: it is a bridge's UART, opened at the
settings its channel's configuration names.

#### Scenario: Unix behaviour is unchanged

- **WHEN** a host opens the port on Unix
- **THEN** it applies exactly these settings, which is what it already did

#### Scenario: An unopenable port keeps its message

- **WHEN** the port cannot be opened
- **THEN** the refusal names the path and the reason, and this requirement adds nothing to it

### Requirement: Exchange budget

A host SHALL give a request one second by default before giving up on it, SHALL report the miss to
its caller, and SHALL leave the link usable: the abandoned request is never completed later, and
the next request on the same link is exchanged normally.

#### Scenario: A silent board times out

- **WHEN** a board sends nothing within the budget
- **THEN** the caller sees a timeout for that request, and the link is not closed

#### Scenario: The link survives a timeout

- **WHEN** a request timed out and the next request on the same link is answered
- **THEN** that second request completes with its own answer

#### Scenario: The budget is one second by default

- **WHEN** a host opens a link and configures no budget
- **THEN** it waits one second before reporting a missing answer

### Requirement: Messages a client ignores

A payload that cannot be an answer to an outstanding request — a map with no
`id`, an `id` of `0`, or an unknown method — is not an error, and a host SHALL
discard it without reporting a failure of any request. A host SHALL count such
frames. A `stream.data` or `stream.record` frame carries no `id` and is routed by
its `stream` member instead, so it is not such a payload.

#### Scenario: An event-shaped frame is ignored

- **WHEN** a host receives a frame whose payload is a map with an unknown method and no `id`
- **THEN** it counts the frame, reports no failure and handles the next frame normally

#### Scenario: A stream frame is routed, not ignored

- **WHEN** a host receives a `stream.data` frame for a stream it opened
- **THEN** the frame's `data` is delivered to that stream's channel and no request is completed by it

#### Scenario: A late answer is discarded

- **WHEN** a board answers a request after the host gave up on it
- **THEN** the answer is discarded and counted, no failure is reported for it, and the next request is exchanged normally

#### Scenario: An answer with an unrelated id is discarded

- **WHEN** an answer carries an `id` no request is waiting for, including `id` `0`
- **THEN** it is discarded and counted, and the link stays usable

### Requirement: Client failures are distinguishable

A host SHALL surface the six wire error kinds as failures distinguishable without reading `message`, and SHALL carry the board's `message` through unchanged. A payload outside the permitted encoding subset SHALL fail as `malformed-frame`, the same kind every other frame fault produces, so a caller never has to interpret a decoder's own vocabulary.

#### Scenario: The three kinds stay apart

- **WHEN** a board answers `unsupported-method`, `invalid-params` or `malformed-frame`
- **THEN** the caller receives three failures it can tell apart without reading the message text

#### Scenario: The added kinds stay apart

- **WHEN** a board answers `path-invalid`, `path-unknown` or `store-full`
- **THEN** the caller receives three failures it can tell apart from one another and from `invalid-params`, without reading the message text

#### Scenario: The board's message survives

- **WHEN** a board answers `invalid-params` with the message `params: expected a map`
- **THEN** the caller reads exactly that message

#### Scenario: A banned encoding is a malformed frame

- **WHEN** a payload uses an indefinite length, a tag, a float, a repeated key or bytes after its first item
- **THEN** the host fails that frame as `malformed-frame`

### Requirement: Method set

Protocol version `1` SHALL define the request methods `ping`, `board.describe`,
`fs.put`, `fs.get`, `fs.list`, `fs.remove`, `stream.open`, `stream.close`,
`stream.configure` and `stream.write`, and the board-to-host frames `stream.data`
and `stream.record`. Every request is answered with exactly one response. A
request naming anything else SHALL fail as `unsupported-method`. A board SHALL
report protocol `1` in every `ping` result.

#### Scenario: Ping is answered

- **WHEN** a host sends a `ping` request
- **THEN** it receives one response whose `result` carries the fields of a ping result

#### Scenario: A file-transfer method is answered

- **WHEN** a host sends an `fs.list` request
- **THEN** it receives one response whose `result` carries the published file entries that fit one frame

#### Scenario: The board description is answered

- **WHEN** a host sends a `board.describe` request
- **THEN** it receives one response whose `result` carries the board identity, the channel declarations the board reports and the carriers it refused

#### Scenario: A stream method is answered

- **WHEN** a host sends a `stream.open` request for a stream the board declared
- **THEN** it receives one response whose `result` carries the stream's transport and frame kind

#### Scenario: An unknown method is refused

- **WHEN** a request names a method this version does not define
- **THEN** the answer is `unsupported-method` carrying the request's `id`

#### Scenario: Diag is not a request method

- **WHEN** a host sends a request whose method is `diag`
- **THEN** the answer is `unsupported-method` carrying the request's `id`, because this version defines no method of that name

### Requirement: Ping result members

A `ping` result SHALL carry `protocol`, the protocol version as an unsigned
integer, `1` for this version; `firmware`, the firmware version string; `hw_id`,
the board serial as a text string of 16 uppercase hexadecimal digits, an
identifier rather than encoded binary data; `uptime`, milliseconds since reset as
an unsigned 64-bit integer that does not wrap, so a value of 2^32 or more is
encoded as an 8-byte integer; and `mp_runtime`, whose members `MP runtime
report` defines.

#### Scenario: Ping reports the board

- **WHEN** a host pings a board running this version
- **THEN** the result carries `protocol` `1`, the firmware version string, the board's 16-uppercase-hex-digit `hw_id`, its milliseconds-since-reset `uptime`, and `mp_runtime`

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

### Requirement: Error kinds

The error kinds SHALL be exactly `unsupported-method`, `invalid-params`,
`malformed-frame`, `path-invalid`, `path-unknown` and `store-full`, and an error
SHALL carry a human-readable `message`. An error SHALL NOT end the link: the
receiver resynchronises on the next delimiter and handles the next frame
normally.

#### Scenario: No other error kind exists

- **WHEN** a request fails
- **THEN** its `kind` is one of the six, and an error carries a human-readable `message`

#### Scenario: A rejected path is distinguishable

- **WHEN** a request names a path that violates the path grammar
- **THEN** the answer is `path-invalid`, and not `invalid-params`

#### Scenario: A missing file is distinguishable

- **WHEN** a `fs.get` request names a well-formed path that holds no published file
- **THEN** the answer is `path-unknown`

#### Scenario: A full store is distinguishable

- **WHEN** a transfer cannot be completed because the store has no room for it
- **THEN** the answer is `store-full`, and not `invalid-params`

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

### Requirement: Firmware version string

The `firmware` string SHALL be the `git describe` text of the nearest reachable
tag whose name begins with `fw-v` when one exists. With no reachable `fw-v*` tag
it SHALL be `0.1.0+<sha>` where `<sha>` is 7 lowercase hexadecimal digits of the
commit. In either form `-dirty` SHALL be appended when the work tree was dirty at
build time. A tag outside the `fw-v*` namespace SHALL NOT name a firmware build.

#### Scenario: A tagged build

- **WHEN** the firmware is built from a commit reachable from an `fw-v*` tag
- **THEN** `firmware` is that tag, with `-dirty` appended if the work tree was dirty

#### Scenario: A build without a firmware tag

- **WHEN** the firmware is built from a commit no `fw-v*` tag reaches
- **THEN** `firmware` is `0.1.0+` followed by 7 lowercase hexadecimal digits of the commit, with `-dirty` appended if the work tree was dirty

#### Scenario: A tag outside the namespace does not name the build

- **WHEN** the firmware is built from a commit reachable only from a platform or CLI tag
- **THEN** `firmware` follows the build-without-a-firmware-tag form

### Requirement: Canonical vectors

`scripts/generate-control-link-fixtures.py` SHALL hold the pinned values and
SHALL reproduce the canonical byte vectors from them, using only the Python 3
standard library. `openspec/fixtures/control-link/` SHALL hold the vectors'
README and SHALL NOT hold committed `.bin` files or the generator. A vector
carrying a valid request or response SHALL be compared byte for byte, encoded
from its pinned values rather than captured from a live board; the negative
vector SHALL only be decoded.

#### Scenario: One vector per frame

- **WHEN** the generator writes the full vector set
- **THEN** it emits `ping.req.bin`, `pong.res.bin`, `describe.req.bin`, `describe.res.bin`, `stream-open.req.bin`, `stream-open.res.bin`, `stream-configure.req.bin`, `stream-configure.res.bin`, `stream-data.bin`, `error.res.bin`, `put.req.bin`, `put.res.bin`, `get.req.bin`, `get.res.bin`, `list.req.bin`, `list.res.bin`, `remove.req.bin`, `remove.res.bin`, `path-invalid.res.bin` and the negative `invalid-indefinite.bin`

#### Scenario: No binary vector is committed

- **WHEN** the fixture source directory is listed from the tracked tree
- **THEN** it holds the README, and neither the generator nor any `.bin` file

#### Scenario: Check reproduces the vectors

- **WHEN** the generator's `--check <dir>` runs against a directory generated from the pinned values
- **THEN** it exits successfully, reports no mismatch, and prints the digest of every vector

#### Scenario: Vectors pin the field values

- **WHEN** either end encodes the pinned request or response — a `ping` request with `id` `1` and no `params`; a `pong` response with `id` `1` and a result of `protocol` `1`, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime` 4296201863 and `mp_runtime` a map whose `heartbeat` is 4242; a `board.describe` request with `id` `1` and no `params`; a `board.describe` response with `id` `1` and a result of `board` `hand_rp2354b`, the channel `serial:0` of transport `uart` on the USB endpoint of the attached device `6790:21973` interface `0`, the channel `swd:0` of transport `uart` on the USB endpoint of the board's interface `4`, and an empty `refused` list; a `stream.open` request with `id` `2` whose `params` carry `stream` `0`; its response with `id` `2` and a result of `transport` `uart` and `frames` `bytes`; a `stream.data` frame for `stream` `0` carrying `data` `616263`; and the answer to a `ping` request with `id` `1` whose `params` is text instead of a map, an error response with `id` `1`, kind `invalid-params` and message `params: expected a map`
- **THEN** its bytes equal the generated vector exactly, delimiters included

#### Scenario: The pinned uptime is past 2^32

- **WHEN** a vector encodes `uptime` 4296201863
- **THEN** the value is an 8-byte unsigned integer, so the vector pins the wide form rather than a wrapping one

#### Scenario: The negative vector is rejected

- **WHEN** either end decodes `invalid-indefinite.bin`, whose payload is the `ping` request with its `method` sent as an indefinite-length text string
- **THEN** it fails the payload as `malformed-frame`, because the vector uses an indefinite-length form

#### Scenario: The fixture version is a literal

- **WHEN** a check encodes `pong.res.bin`
- **THEN** it writes the literal `0.1.0+fixture`; the version-string convention constrains what a board reports, not the value a vector pins

#### Scenario: A block-sized block is pinned

- **WHEN** a check encodes `put.req.bin`, whose pinned request carries 4096 data bytes
- **THEN** its frame is at most 4608 bytes and its data member is exactly those 4096 bytes

### Requirement: Protocol ownership

The control-link definition and its canonical fixtures SHALL live only in this repository, with
`openspec/specs/control-link/spec.md` authoritative and `scripts/generate-control-link-fixtures.py`
the sole source of fixture bytes. Firmware development, host tests and integration SHALL generate
the bytes from that generator; there is no copy of the definition, committed binary fixture or
snapshot to keep in step.

#### Scenario: The firmware side reads this repository

- **WHEN** firmware development, integration or tests need the protocol or the byte vectors
- **THEN** they read the definition at its authoritative path and generate the bytes from this repository's generator, with no copy or snapshot step, and `openspec/fixtures/control-link/` holds only the vectors' README

#### Scenario: A fixture change reaches both ends

- **WHEN** the pinned values or generator in this repository change
- **THEN** host and firmware tests generate the new bytes from the same source, with nothing to re-sync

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

### Requirement: No checksum in a block stream

The protocol SHALL define no per-frame checksum, because the USB transport already
carries its own, and the framing layer SHALL NOT split a value across frames.
Version 0's one over-frame method is `fs.put`, an ordered block stream inside one
method, and it SHALL carry no checksum, digest or CRC of its own: the board stores
and returns bytes and never judges their content.

#### Scenario: Framing never fragments

- **WHEN** a value does not fit in one frame
- **THEN** the framing layer reports `malformed-frame` and never splits the value across frames

#### Scenario: The block stream carries no checksum

- **WHEN** a host uploads a file with `fs.put`
- **THEN** no request or result carries a checksum, digest or CRC member

#### Scenario: Content is the host's judgement

- **WHEN** a host reads a file back with `fs.get`
- **THEN** the host, not the board, decides whether the bytes are the ones it installed

### Requirement: File paths

A file SHALL be named by a path: UTF-8 text beginning with `/`, with non-empty
segments separated by `/`, no `.` or `..` segment, no trailing `/`, no NUL, and at
most 128 bytes. Matching SHALL be byte for byte, with no case folding and no
Unicode normalisation. A path SHALL name a file and never a directory.

#### Scenario: A well-formed path names one file

- **WHEN** a request carries `/product/actions.py`
- **THEN** it addresses exactly one file and is accepted by the grammar

#### Scenario: A relative path is refused

- **WHEN** a request carries `product/actions.py`
- **THEN** the answer is `path-invalid`

#### Scenario: A dot segment is refused

- **WHEN** a request carries `/product/../board/alias`
- **THEN** the answer is `path-invalid`, so the path cannot address another file

#### Scenario: A single dot segment is refused

- **WHEN** a request carries `/./alias`
- **THEN** the answer is `path-invalid`, because no segment may be `.`

#### Scenario: An empty segment is refused

- **WHEN** a request carries `/product//alias`
- **THEN** the answer is `path-invalid`, because every segment between slashes is non-empty

#### Scenario: A NUL byte is refused

- **WHEN** a request carries a path containing a NUL character
- **THEN** the answer is `path-invalid`

#### Scenario: Bytes decide identity

- **WHEN** files exist at `/Product/A.py` and `/product/a.py`
- **THEN** they are two distinct files, because matching applies no case folding or normalisation

#### Scenario: A trailing slash is refused

- **WHEN** a request carries `/product/`
- **THEN** the answer is `path-invalid`, because no path names a directory

#### Scenario: An oversized path is refused

- **WHEN** a request carries a path longer than 128 bytes
- **THEN** the answer is `path-invalid`

### Requirement: `fs.put` carries one block

A `fs.put` request SHALL carry `path`, `size`, `offset` and `data`, and its result
SHALL carry `next_offset` and `complete`. `data` SHALL be at most 4096 bytes;
`offset` SHALL equal the next offset the board expects, `offset` plus the data
length SHALL NOT exceed `size`, and `size` SHALL NOT change within one transfer.
`size`, `offset` and `next_offset` SHALL be unsigned integers.

#### Scenario: The first block is accepted

- **WHEN** a host sends `fs.put` with `offset` `0`, a `size` of 8000 and 4096 data bytes
- **THEN** the result carries `next_offset` `4096` and `complete` false

#### Scenario: An out-of-order block is refused

- **WHEN** a host sends `offset` `4096` when the board expects `0`
- **THEN** the answer is `invalid-params`

#### Scenario: A block larger than 4096 is refused

- **WHEN** a request carries 4097 data bytes, which still fits one frame
- **THEN** the answer is `invalid-params`

#### Scenario: The block would pass the declared size

- **WHEN** a request's `offset` plus its data length exceeds `size`
- **THEN** the answer is `invalid-params`

#### Scenario: The declared size changes mid-transfer

- **WHEN** a later block at a nonzero offset carries a different `size` than the transfer's first block
- **THEN** the answer is `invalid-params`

#### Scenario: The last block completes the file

- **WHEN** a block's `next_offset` equals `size`
- **THEN** its result carries `complete` true

#### Scenario: An empty file is legal

- **WHEN** a host sends `size` `0` with `offset` `0` and no data bytes
- **THEN** the result carries `complete` true and an empty file is published

### Requirement: `fs.put` publishes a file on completion

A file SHALL become readable only when its last block arrives. Until then
`fs.get` for that path SHALL answer `path-unknown`, or serve the bytes the file
held before the rewrite where the board kept them: a board may keep the previous
file until the rewrite completes or overwrite it in place. A transfer SHALL be
abandoned when the host detaches or starts another transfer, publishing no new
file.

#### Scenario: A partial transfer is invisible

- **WHEN** a host has sent three of five blocks and then sends `fs.get` for that path
- **THEN** the answer is `path-unknown`, or the previously published bytes if the board kept them

#### Scenario: A detaching host publishes nothing new

- **WHEN** the host closes the port part-way through a transfer
- **THEN** that path gains no published file

#### Scenario: An abandoned rewrite leaves the path unknown

- **WHEN** a board writes blocks in place and the host detaches before the last block
- **THEN** `fs.get` for that path answers `path-unknown`, not the bytes the file held before the rewrite

#### Scenario: Starting over discards the incomplete transfer

- **WHEN** a host sends `offset` `0` for a path whose transfer is incomplete
- **THEN** the new transfer replaces the incomplete one and the earlier bytes are never readable

### Requirement: `fs.get` reads a published file

A `fs.get` request SHALL carry `path`, `offset` and `len`, and its result SHALL
carry `data`, `size` and `next_offset`. `len` SHALL be 1 through 4096, `offset`
SHALL NOT exceed the file's size, and `data` SHALL be that part of the file,
shorter than `len` only at the end. `offset`, `len`, `size` and `next_offset`
SHALL be unsigned integers.

#### Scenario: A block is read

- **WHEN** a host reads 4096 bytes at `offset` `0` of an 8000-byte file
- **THEN** the result carries 4096 bytes, `size` `8000` and `next_offset` `4096`

#### Scenario: The tail is short

- **WHEN** a host asks for 4096 bytes at `offset` `4096` of an 8000-byte file
- **THEN** the result carries 3904 bytes and `next_offset` `8000`

#### Scenario: An offset past the end is refused

- **WHEN** a host asks for bytes at an `offset` greater than the file's `size`
- **THEN** the answer is `invalid-params`

#### Scenario: A negative offset is refused

- **WHEN** a request carries an `offset` that is a negative integer
- **THEN** the answer is `invalid-params`, because every offset is unsigned

#### Scenario: A length larger than one block is refused

- **WHEN** a request carries `len` `4097`
- **THEN** the answer is `invalid-params`

#### Scenario: A zero length is refused

- **WHEN** a request carries `len` `0`
- **THEN** the answer is `invalid-params`, because a read asks for at least one byte

### Requirement: `fs.list` reports published files

A `fs.list` request SHALL carry an optional `prefix`, and its result SHALL carry
`entries`, each with `path` and `size`. It SHALL list only published files,
filtered by `prefix` compared as a byte prefix when one is given, sorted by `path`
bytes ascending, and bounded to the entries one frame can carry; a complete
listing SHALL NOT be promised. Each `size` SHALL be an unsigned integer.

#### Scenario: The board reports the entries it can carry

- **WHEN** more files are published than one frame can carry and a host sends `fs.list`
- **THEN** the request succeeds and the result carries only the entries the board can fit, each with `path` and `size`

#### Scenario: A prefix filters by bytes

- **WHEN** a host sends `fs.list` with `prefix` `/product/`
- **THEN** only paths beginning with those bytes are returned

#### Scenario: Order does not depend on the store

- **WHEN** the store is listed twice and its own order differs between the calls
- **THEN** each result is sorted by path bytes ascending, and the two results may list different entries because a listing is truncated, never differently ordered ones

#### Scenario: An incomplete file is not listed

- **WHEN** a transfer to a new path has not completed
- **THEN** that path does not appear in `fs.list`

#### Scenario: No prefix omits params

- **WHEN** a host lists everything with no filter
- **THEN** the request carries no `params` member at all

### Requirement: `fs.remove` deletes a file

A `fs.remove` request SHALL carry `path` and SHALL delete the file published
there. It SHALL succeed whether or not that path holds a published file, and its
result SHALL be an empty map.

#### Scenario: A published file is deleted

- **WHEN** a host removes a path that holds a published file
- **THEN** the file is no longer listed and `fs.get` for it answers `path-unknown`

#### Scenario: Removing a missing path succeeds

- **WHEN** a host removes a path that holds no published file
- **THEN** the request succeeds, so a caller tidying a directory needs no preliminary read

#### Scenario: A bad path is still refused

- **WHEN** a host removes a path that violates the grammar
- **THEN** the answer is `path-invalid`

### Requirement: A channel locator's spelling

A channel locator SHALL be the text `<word>:<n>`, where `<word>` is one to
sixteen lowercase ASCII letters, digits or underscores beginning with a letter,
and `<n>` is a decimal number with no leading zero that fits an unsigned 16-bit
integer. No other text is a locator, so a reading end SHALL refuse a value that is
not one instead of naming a channel by it.

#### Scenario: A locator names a kind and a number

- **WHEN** either end reads the locator `serial:4`
- **THEN** it is a locator whose word is `serial` and whose number is 4, whatever channels a board has

#### Scenario: A malformed locator is not a locator

- **WHEN** either end reads `serial:00`, `swd:01`, `serial:`, `I2C:0`, `:0`, `a:65536` or `uart:0:1`
- **THEN** it is not a locator, and the reading end refuses it rather than naming a channel by it

### Requirement: A locator's word carries no meaning

The `<word>` names the channel and carries no meaning a reading end may act on: a host
SHALL NOT derive a transport, a setting rule or a behavior from it. The spelling is the
locator's whole wire form: it travels as that text and nothing else.

#### Scenario: A word beyond the original two is a locator

- **WHEN** either end reads `i2c:0`, `swo:2` or `rtt_terminal:1`
- **THEN** each is a locator, and the reading end names no behavior from its word

#### Scenario: The spelling is the wire form

- **WHEN** either end encodes the locator `swd:0`
- **THEN** it writes the text `swd:0`, the same bytes a locator has always been written as

### Requirement: A channel locator's order

Locators SHALL be ordered by `<word>` as a byte string, then numerically within a
word, so `i2c:0` precedes `rtt:0`, `serial:9` precedes `serial:10` and
`serial:10` precedes `swd:0`. Every surface that lists channels - a channel
listing and a lend result - SHALL use that order.

#### Scenario: Order is by word, then numeric

- **WHEN** either end orders the locators `swd:0`, `serial:10`, `serial:2` and `i2c:0`
- **THEN** the order is `i2c:0`, `serial:2`, `serial:10` and then `swd:0`

#### Scenario: Order is numeric, not lexicographic

- **WHEN** either end orders the locators `serial:2`, `serial:10` and `swd:0`
- **THEN** the order is `serial:2`, `serial:10` and then `swd:0`

### Requirement: Board description result members

A `board.describe` result SHALL carry `board`, a non-empty text string naming the
board's model; `channels`, an array of channel declarations; and `refused`, an
array of refusal objects, in that key order. The `board` string SHALL equal the
identifier the board's REPL reports. `channels` MAY be empty, and its declarations
SHALL be ordered by the locator order `A channel locator's order` defines.

#### Scenario: The board names itself

- **WHEN** a host asks a board for its description
- **THEN** the result carries `board` whose value is the same identifier the board's REPL prints for its model

#### Scenario: A board with no channels declares an empty list

- **WHEN** a board reports no channel declarations
- **THEN** the result carries `channels` as an empty array, not an absent member

#### Scenario: Declarations follow the locator order

- **WHEN** a board declares the locators `swd:0` and `serial:0`
- **THEN** the declarations appear with `serial:0` first

#### Scenario: Nothing refused is an empty list

- **WHEN** a board applied every carrier its package declares, or publishes no package
- **THEN** the result carries `refused` as an empty array, not an absent member

### Requirement: Board description channel declaration members

Each channel declaration SHALL be a map carrying `channel`, a locator spelled as
`A channel locator's spelling` defines; `transport`, one of the transports this
version defines; and `endpoint`, a map, in that order. This version defines the
transport `uart`. The endpoint map SHALL carry `type`, `usb` or `control`. The
keys of an endpoint map SHALL appear in the order this requirement and its
scenarios state them.

#### Scenario: A self declaration names an interface

- **WHEN** a board declares the channel `swd:0` as a UART on its own interface `4`
- **THEN** the declaration is `{"channel":"swd:0","transport":"uart","endpoint":{"type":"usb","device":"board","interface":4}}`; a `board` endpoint carries `device`, `board` for an interface of the board's own USB device, and `interface`, the USB interface number that carries the channel, and carries neither `vid`, `pid` nor `serial`

#### Scenario: A usb declaration names a device

- **WHEN** a board declares the channel `serial:0` as a UART on interface `0` of the device `6790:21973`
- **THEN** the declaration carries `channel`, `transport`, and an endpoint of `type` `usb`, `device` `attached`, `vid` `6790`, `pid` `21973` and `interface` `0`, in that order; an `attached` endpoint for another USB device the board carries also carries a non-zero `vid` and `pid` and MAY carry a `serial` text string

#### Scenario: A channel on the control link

- **WHEN** a board declares the channel `serial:4` as a UART multiplexed on control stream `1`
- **THEN** the declaration is `{"channel":"serial:4","transport":"uart","endpoint":{"type":"control","stream":1}}`; a `control` endpoint carries `stream`, the stream number the board multiplexes this channel on, and nothing else

#### Scenario: A transport this version does not define

- **WHEN** a board declares the transport `i2c`
- **THEN** a host of this version fails the description as untrusted, and no port or stream of that board is opened

### Requirement: A declaration's keys appear in a fixed order

A declaration's keys SHALL appear in the order `Board description channel
declaration members` lists them, and a member the board does not state SHALL be
omitted rather than sent as `null`, so that two conforming encoders produce the
same bytes for one declaration.

#### Scenario: An omitted optional member is absent

- **WHEN** a board declares an `attached` endpoint whose device has no unique serial
- **THEN** the endpoint carries no `serial` member, rather than an empty or null one

#### Scenario: The declaration key order is fixed

- **WHEN** either end encodes a declaration that carries every member its endpoint allows
- **THEN** the keys appear in the order the members requirement lists them, so two conforming encoders produce the same bytes

### Requirement: Board description parameters

A `board.describe` request SHALL accept no parameters. A `params` member that is not
a map SHALL fail as `invalid-params` with the message `params: expected a map`, the
rule a `ping` request obeys.

#### Scenario: A request without parameters is answered

- **WHEN** a host sends a `board.describe` request with no `params`
- **THEN** the request is answered with the board's description

#### Scenario: Parameters of the wrong type are refused

- **WHEN** a host sends a `board.describe` request whose `params` is text
- **THEN** the answer is `invalid-params` carrying the message `params: expected a map`

### Requirement: Stream frames

The board SHALL deliver a control-endpoint channel's data as board-to-host frames
carrying no `id`. A byte-stream transport's data SHALL travel in `stream.data`
frames carrying `stream`, the stream number, and `data`, a byte string, in that
order; a frame MAY carry any number of bytes up to the frame limit and a run of
bytes MAY be split across frames freely.

#### Scenario: Bytes arrive on a stream

- **WHEN** four bytes arrive on an open byte-stream stream's lines
- **THEN** the board emits a `stream.data` frame whose `data` is those four bytes, in order

#### Scenario: A long run is split

- **WHEN** more bytes arrive on a byte stream than one frame carries
- **THEN** the board emits several `stream.data` frames in order whose `data` members concatenate to the run

### Requirement: Record frames

A record transport's data SHALL travel in `stream.record` frames of the same
members as `stream.data`, one record per frame, never split.

#### Scenario: A record stays whole

- **WHEN** a record transport's source yields a record and the frame limit cannot hold it whole
- **THEN** the board drops the record and emits no partial frame

### Requirement: A full stream buffer drops

A frame SHALL be dropped whole when its stream's buffer is full: a byte stream
drops bytes, a record stream drops records, and neither is counted or reported.

#### Scenario: A full buffer drops

- **WHEN** a stream's buffer is full and more bytes or records arrive
- **THEN** the board drops what does not fit, emits no frame for it, and keeps serving the control link, the REPL and the DAP channel

### Requirement: Stream methods' parameters and results

`stream.open` SHALL take `stream`, a stream number the board declares, and answer
`transport` and `frames`, `bytes` or `records`, in that order; a stream the board
does not declare, or that is already open, SHALL fail as `invalid-params`.
`stream.close` SHALL take `stream` and answer an empty map.

#### Scenario: A declared stream opens

- **WHEN** a host sends `stream.open` with `stream` `0` and the board declares `stream` `0` as a UART
- **THEN** the result is `{"transport":"uart","frames":"bytes"}`

#### Scenario: An undeclared stream is refused

- **WHEN** a host sends `stream.open` with `stream` `9` and the board declares no such stream
- **THEN** the answer is `invalid-params` naming `stream`

### Requirement: Stream configuration

`stream.configure` SHALL take `stream` followed by flat transport settings named
and spelled as `channel-management` defines for document channels. Undefined
members or out-of-range values SHALL fail as `invalid-params` naming the member,
with previous settings unchanged. A UART `baud_rate` above the maximum its
peripheral can produce from its own clock SHALL fail as `invalid-params` naming
`baud_rate`, preserving the entire previous configuration.

#### Scenario: Settings the transport does not define

- **WHEN** a host sends `stream.configure` for a UART stream whose members carry `clock_hz`
- **THEN** the answer is `invalid-params` naming `clock_hz`, and the stream's bit rate is unchanged

#### Scenario: A bit rate beyond the hardware

- **WHEN** a host sends `stream.configure` for a UART stream with a `baud_rate` above the highest rate the peripheral can produce from its own clock
- **THEN** the board refuses the request as `invalid-params` naming `baud_rate`, and the stream's previous configuration stays in effect instead of silently running at the highest rate

### Requirement: Stream write

`stream.write` SHALL take `stream` and `data`, a byte string of at most one block,
and answer `accepted`, the number of bytes the stream took; bytes the stream could
not take SHALL NOT be queued.

#### Scenario: A write reports what was taken

- **WHEN** a host sends `stream.write` with 100 bytes and the stream's lines take 40 before the board must serve other work
- **THEN** the result is `accepted` `40`, and the remaining 60 bytes are not queued

#### Scenario: A write to an unopen stream

- **WHEN** a host sends `stream.write` for a stream that is not open
- **THEN** the answer is `invalid-params` naming `stream`

### Requirement: Stream traffic shares the link without starving it

The board SHALL interleave stream frames with request responses on the control
link so that neither starves: while stream data is pending a request SHALL still
be answered within the exchange budget, and while requests arrive continuously an
open stream with pending data SHALL still emit frames. A stream frame SHALL be
written as one whole frame between two responses, never inside one.

#### Scenario: Streams do not delay answers

- **WHEN** a stream has data pending continuously and a host sends a `ping`
- **THEN** the `ping` answer arrives within the exchange budget

#### Scenario: Requests do not stop capture

- **WHEN** a host sends `fs.put` requests back to back while a stream has data pending
- **THEN** stream frames still reach the host during the transfer

#### Scenario: A frame is never interleaved

- **WHEN** the board writes a response while a stream frame is queued
- **THEN** the host receives each as one contiguous run of bytes

### Requirement: Board description refusals

Each `refused` object SHALL carry `channel`, the locator of the carrier entry the
board could not apply, and `reason`, a non-empty text string a person can act on,
in that order. A board SHALL list a carrier it refused instead of declaring the
channel, and SHALL NOT list a channel it declares.

#### Scenario: A carrier names a reserved pin

- **WHEN** the package's carriers declare a `board` UART on a pin the board reserves, such as the DUT debug lines
- **THEN** `refused` carries that channel with a reason naming the pin and its reservation, and `channels` does not declare it

#### Scenario: A carrier finds no free instance

- **WHEN** the package's carriers declare two `board` UARTs on a board with one UART no build-time channel uses
- **THEN** `refused` carries the second with a reason naming the peripheral and that no instance is free, the first is declared, and the board's own `swd:0` declaration is unchanged

#### Scenario: Every carrier applied

- **WHEN** the board applied every carrier its package declares
- **THEN** `refused` is an empty array

### Requirement: Control-link vectors are generated into an explicit directory

The control-link generator `scripts/generate-control-link-fixtures.py` SHALL use only the Python 3 standard library, with no third-party package, and SHALL accept `--write <dir>` to generate every vector into the named directory and `--check <dir>` to compare that directory against its pinned values and print each digest. It SHALL write no generated file into `openspec/fixtures/control-link/`.

#### Scenario: Write targets the named directory

- **WHEN** the generator's `--write <dir>` runs with an output directory outside the source tree
- **THEN** every vector is written into that directory, and the fixture source directory is unchanged

#### Scenario: Check refuses a missing or different vector

- **WHEN** the generator's `--check <dir>` runs against a directory missing a vector or holding different bytes
- **THEN** it exits non-zero naming the missing or mismatching vector

#### Scenario: Generation uses only the standard library

- **WHEN** the generator runs in a Python 3 environment with no third-party packages installed
- **THEN** it generates and checks every vector without importing a third-party package

#### Scenario: Writing into the source tree is refused

- **WHEN** `--write` names `openspec/fixtures/control-link/`
- **THEN** the generator refuses and writes no binary vector there
### Requirement: DTR stays asserted on an open board port

A host SHALL request DTR as part of opening a board port and SHALL NOT clear it while the port stays
open. A board's USB stack treats an unasserted DTR as a disconnected channel and stops serving it; the
Unix terminal layer raises DTR on open, while Windows leaves it low unless the host asks.

#### Scenario: A refused request is not an open failure

- **WHEN** a serial driver refuses the DTR request while the port opens successfully
- **THEN** the port stays open and the board's silence is reported against the exchange budget, not as an open failure

#### Scenario: The control port answers on Windows

- **WHEN** a host opens a board's control-link port on Windows and sends a request the board implements
- **THEN** the board answers within the exchange budget, because DTR was asserted with the open
