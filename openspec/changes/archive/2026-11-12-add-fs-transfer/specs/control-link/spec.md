# Spec Delta

## MODIFIED Requirements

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

### Requirement: Method set

Version 0 SHALL define exactly five request methods — `ping`, `fs.put`, `fs.get`,
`fs.list` and `fs.remove` — each answered with one response, and no event. A
request naming anything else, `diag` included, SHALL fail as `unsupported-method`.

#### Scenario: Ping is answered

- **WHEN** a host sends a `ping` request
- **THEN** it receives one response whose `result` carries the fields of a ping result

#### Scenario: A file-transfer method is answered

- **WHEN** a host sends an `fs.list` request
- **THEN** it receives one response whose `result` carries the published file entries that fit one frame

#### Scenario: An unknown method is refused

- **WHEN** a request names a method this version does not define
- **THEN** the answer is `unsupported-method` carrying the request's `id`

#### Scenario: Diag is not a request method

- **WHEN** a host sends a request whose method is `diag`
- **THEN** the answer is `unsupported-method` carrying the request's `id`, because this version defines no method of that name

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

### Requirement: Canonical vectors

`openspec/fixtures/control-link/` SHALL hold the canonical byte vectors
`ping.req.bin`, `pong.res.bin`, `error.res.bin`, `put.req.bin`, `put.res.bin`,
`get.req.bin`, `get.res.bin`, `list.req.bin`, `list.res.bin`, `remove.req.bin`,
`remove.res.bin` and `path-invalid.res.bin`, plus the negative vector `invalid-indefinite.bin`,
generated from pinned values by `generate.py`. A vector that carries a valid
request or response SHALL be compared byte for byte, encoded from its pinned
values rather than captured from a live board; the negative vector SHALL only be
decoded. `generate.py --check` SHALL reproduce every file and print its digest.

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

#### Scenario: A block-sized block is pinned

- **WHEN** a check encodes `put.req.bin`, whose pinned request carries 4096 data bytes
- **THEN** its frame is at most 4608 bytes and its data member is exactly those 4096 bytes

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

## REMOVED Requirements

### Requirement: No per-frame checksum

**Reason**: The requirement's second claim — that version 0 defines no method
carrying a value larger than one frame — is retired by this change: version 0 now
defines `fs.put`, an ordered block stream inside one method. Keeping the claim
would state the opposite of the method set the same spec defines.

**Migration**: The surviving rules move to the added requirement "No checksum in
a block stream": the framing layer still never splits a value across frames, and
no frame carries redundancy because the USB transport already does.

## ADDED Requirements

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

A file SHALL become readable only when its last block arrives. Until then the
board SHALL serve the file previously published at that path, if any. A transfer
SHALL be abandoned when the host detaches or starts another transfer, publishing no new
file.

#### Scenario: A partial transfer is invisible

- **WHEN** a host has sent three of five blocks and then sends `fs.get` for that path
- **THEN** the answer is `path-unknown`, or the previously published bytes if a file existed there

#### Scenario: A detaching host publishes nothing new

- **WHEN** the host closes the port part-way through a transfer
- **THEN** that path gains no published file, and the board's previous content is unchanged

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
