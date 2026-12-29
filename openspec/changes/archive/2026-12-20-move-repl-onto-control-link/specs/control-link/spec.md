# Spec Delta

## MODIFIED Requirements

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

- **WHEN** a board declares the channel `swd:0` as a UART on its own interface `4`
- **THEN** the declaration is `{"channel":"swd:0","transport":"uart","endpoint":{"type":"usb","device":"board","interface":4}}`

#### Scenario: A usb declaration names a device

- **WHEN** a board declares the channel `serial:0` as a UART on interface `0` of the device `6790:21973`
- **THEN** the declaration carries `channel`, `transport`, and an endpoint of `type` `usb`, `device` `attached`, `vid` `6790`, `pid` `21973` and `interface` `0`, in that order

#### Scenario: A channel on the control link

- **WHEN** a board declares the channel `serial:4` as a UART multiplexed on control stream `1`
- **THEN** the declaration is `{"channel":"serial:4","transport":"uart","endpoint":{"type":"control","stream":1}}`

#### Scenario: A transport this version does not define

- **WHEN** a board declares the transport `i2c`
- **THEN** a host of this version fails the description as untrusted, and no port or stream of that board is opened

### Requirement: Canonical vectors

`openspec/fixtures/control-link/` SHALL hold the canonical byte vectors, generated
from pinned values by `generate.py`, and `generate.py --check` SHALL reproduce
every file and print its digest. A vector carrying a valid request or response
SHALL be compared byte for byte, encoded from its pinned values rather than
captured from a live board; the negative vector SHALL only be decoded.

#### Scenario: One vector per frame

- **WHEN** the fixture directory is listed
- **THEN** it holds `ping.req.bin`, `pong.res.bin`, `describe.req.bin`, `describe.res.bin`, `stream-open.req.bin`, `stream-open.res.bin`, `stream-data.bin`, `error.res.bin`, `put.req.bin`, `put.res.bin`, `get.req.bin`, `get.res.bin`, `list.req.bin`, `list.res.bin`, `remove.req.bin`, `remove.res.bin`, `path-invalid.res.bin` and the negative `invalid-indefinite.bin`

#### Scenario: Check reproduces the vectors

- **WHEN** `generate.py --check` runs in the fixtures directory
- **THEN** it exits successfully, reports no mismatch, and prints the digest of every vector

#### Scenario: Vectors pin the field values

- **WHEN** either end encodes the pinned request or response — a `ping` request with `id` `1` and no `params`; a `pong` response with `id` `1` and a result of `protocol` `1`, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime` 4296201863 and `mp_runtime` a map whose `heartbeat` is 4242; a `board.describe` request with `id` `1` and no `params`; a `board.describe` response with `id` `1` and a result of `board` `hand_rp2354b`, the channel `serial:0` of transport `uart` on the USB endpoint of the attached device `6790:21973` interface `0`, the channel `swd:0` of transport `uart` on the USB endpoint of the board's interface `4`, and an empty `refused` list; a `stream.open` request with `id` `2` whose `params` carry `stream` `0`; its response with `id` `2` and a result of `transport` `uart` and `frames` `bytes`; a `stream.data` frame for `stream` `0` carrying `data` `616263`; and the answer to a `ping` request with `id` `1` whose `params` is text instead of a map, an error response with `id` `1`, kind `invalid-params` and message `params: expected a map`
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

## ADDED Requirements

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


## REMOVED Requirements

### Requirement: DTR stays asserted while a board port is open
**Reason**: The rule is unchanged, but its scenario promised that a board's REPL USB port answers on Windows, and no REPL USB port enumerates any more - the REPL travels the control link as the `repl:0` channel.

**Migration**: The ADDED requirement `DTR stays asserted on an open board port` carries the same rule and the scenarios that still describe the board's ports; the REPL-port scenario is obsolete, not deferred.

