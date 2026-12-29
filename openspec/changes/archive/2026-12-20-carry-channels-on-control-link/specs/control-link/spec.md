# Spec Delta

## MODIFIED Requirements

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
- **THEN** it receives one response whose `result` carries the board identity, the channel declarations the board reports

#### Scenario: A stream method is answered

- **WHEN** a host sends a `stream.open` request for a stream the board declared
- **THEN** it receives one response whose `result` carries the stream's transport and frame kind

#### Scenario: An unknown method is refused

- **WHEN** a request names a method this version does not define
- **THEN** the answer is `unsupported-method` carrying the request's `id`

#### Scenario: Diag is not a request method

- **WHEN** a host sends a request whose method is `diag`
- **THEN** the answer is `unsupported-method` carrying the request's `id`, because this version defines no method of that name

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

### Requirement: Canonical vectors

`openspec/fixtures/control-link/` SHALL hold the canonical byte vectors, generated
from pinned values by `generate.py`, and `generate.py --check` SHALL reproduce
every file and print its digest. A vector carrying a valid request or response
SHALL be compared byte for byte, encoded from its pinned values rather than
captured from a live board; the negative vector SHALL only be decoded.

#### Scenario: One vector per frame

- **WHEN** the fixture directory is listed
- **THEN** it holds `ping.req.bin`, `pong.res.bin`, `describe.req.bin`, `describe.res.bin`, `stream-open.req.bin`, `stream-open.res.bin`, `stream-configure.req.bin`, `stream-configure.res.bin`, `stream-data.bin`, `error.res.bin`, `put.req.bin`, `put.res.bin`, `get.req.bin`, `get.res.bin`, `list.req.bin`, `list.res.bin`, `remove.req.bin`, `remove.res.bin`, `path-invalid.res.bin` and the negative `invalid-indefinite.bin`

#### Scenario: Check reproduces the vectors

- **WHEN** `generate.py --check` runs in the fixtures directory
- **THEN** it exits successfully, reports no mismatch, and prints the digest of every vector

#### Scenario: Vectors pin the field values

- **WHEN** either end encodes the pinned request or response — a `ping` request with `id` `1` and no `params`; a `pong` response with `id` `1` and a result of `protocol` `1`, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime` 4296201863 and `mp_runtime` a map whose `heartbeat` is 4242; a `board.describe` request with `id` `1` and no `params`; a `board.describe` response with `id` `1` and a result of `board` `hand_rp2354b`, the channel `serial:0` of transport `uart` on the USB endpoint of the attached device `6790:21973` interface `0`, and the channel `swd:0` of transport `uart` on the USB endpoint of the board's interface `6`; a `stream.open` request with `id` `2` whose `params` carry `stream` `0`; its response with `id` `2` and a result of `transport` `uart` and `frames` `bytes`; a `stream.data` frame for `stream` `0` carrying `data` `616263`; and the answer to a `ping` request with `id` `1` whose `params` is text instead of a map, an error response with `id` `1`, kind `invalid-params` and message `params: expected a map`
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

### Requirement: Board description channel declaration members

Each channel declaration SHALL be a map carrying `channel`, a locator spelled as
`A channel locator's spelling` defines; `transport`, one of the transports this
version defines; and `endpoint`, a map, in that order. This version defines the
transport `uart`. The endpoint map SHALL carry `type`, `usb` or `control`. A `usb`
endpoint SHALL carry `device`, `board` for an interface of the board's own USB
device or `attached` for another USB device the board carries, and `interface`,
the USB interface number that carries the channel; an `attached` endpoint SHALL
also carry a non-zero `vid` and `pid` and MAY carry a `serial` text string, while
a `board` endpoint SHALL carry neither. A `control` endpoint SHALL carry `stream`,
the stream number the board multiplexes this channel on, and nothing else. The
keys of an endpoint map SHALL appear in the order this requirement lists them.

#### Scenario: A self declaration names an interface

- **WHEN** a board declares the channel `swd:0` as a UART on its own interface `6`
- **THEN** the declaration is `{"channel":"swd:0","transport":"uart","endpoint":{"type":"usb","device":"board","interface":6}}`

#### Scenario: A usb declaration names a device

- **WHEN** a board declares the channel `serial:0` as a UART on interface `0` of the device `6790:21973`
- **THEN** the declaration carries `channel`, `transport`, and an endpoint of `type` `usb`, `device` `attached`, `vid` `6790`, `pid` `21973` and `interface` `0`, in that order

#### Scenario: A channel on the control link

- **WHEN** a board declares the channel `serial:4` as a UART multiplexed on control stream `0`
- **THEN** the declaration is `{"channel":"serial:4","transport":"uart","endpoint":{"type":"control","stream":0}}`

#### Scenario: A transport this version does not define

- **WHEN** a board declares the transport `i2c`
- **THEN** a host of this version fails the description as untrusted, and no port or stream of that board is opened

## ADDED Requirements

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

`stream.configure` SHALL take `stream` followed by the transport's settings members,
named and spelled as `channel-management` defines them for the document's channel
entries — flat, as every other request's members are. A member the transport does not
define or a value out of range SHALL fail as `invalid-params` naming the member,
and the stream's previous settings SHALL stay in effect.

#### Scenario: Settings the transport does not define

- **WHEN** a host sends `stream.configure` for a UART stream whose members carry `clock_hz`
- **THEN** the answer is `invalid-params` naming `clock_hz`, and the stream's bit rate is unchanged

#### Scenario: A bit rate beyond the hardware

- **WHEN** a host sends `stream.configure` for a UART stream with a `baud_rate` above what the peripheral can produce
- **THEN** the board accepts the request, runs at the highest rate it produces and tells the host nothing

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
