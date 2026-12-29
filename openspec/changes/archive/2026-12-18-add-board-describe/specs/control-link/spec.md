# Spec Delta

## MODIFIED Requirements

### Requirement: Method set

Version 0 SHALL define exactly six request methods — `ping`, `board.describe`,
`fs.put`, `fs.get`, `fs.list` and `fs.remove` — each answered with one response, and no
event. A request naming anything else, `diag` included, SHALL fail as `unsupported-method`.

#### Scenario: Ping is answered

- **WHEN** a host sends a `ping` request
- **THEN** it receives one response whose `result` carries the fields of a ping result

#### Scenario: A file-transfer method is answered

- **WHEN** a host sends an `fs.list` request
- **THEN** it receives one response whose `result` carries the published file entries that fit one frame

#### Scenario: The board description is answered

- **WHEN** a host sends a `board.describe` request
- **THEN** it receives one response whose `result` carries the board identity and the channel declarations the board reports

#### Scenario: An unknown method is refused

- **WHEN** a request names a method this version does not define
- **THEN** the answer is `unsupported-method` carrying the request's `id`

#### Scenario: Diag is not a request method

- **WHEN** a host sends a request whose method is `diag`
- **THEN** the answer is `unsupported-method` carrying the request's `id`, because this version defines no method of that name

### Requirement: Canonical vectors

`openspec/fixtures/control-link/` SHALL hold the canonical byte vectors, generated
from pinned values by `generate.py`, and `generate.py --check` SHALL reproduce
every file and print its digest. A vector carrying a valid request or response
SHALL be compared byte for byte, encoded from its pinned values rather than
captured from a live board; the negative vector SHALL only be decoded.

#### Scenario: One vector per frame

- **WHEN** the fixture directory is listed
- **THEN** it holds `ping.req.bin`, `pong.res.bin`, `describe.req.bin`, `describe.res.bin`, `error.res.bin`, `put.req.bin`, `put.res.bin`, `get.req.bin`, `get.res.bin`, `list.req.bin`, `list.res.bin`, `remove.req.bin`, `remove.res.bin`, `path-invalid.res.bin` and the negative `invalid-indefinite.bin`

#### Scenario: Check reproduces the vectors

- **WHEN** `generate.py --check` runs in the fixtures directory
- **THEN** it exits successfully, reports no mismatch, and prints the digest of every vector

#### Scenario: Vectors pin the field values

- **WHEN** either end encodes the pinned request or response — a `ping` request with `id` `1` and no `params`; a `pong` response with `id` `1` and a result of `protocol` `0`, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime` 4296201863 and `mp_runtime` a map whose `heartbeat` is 4242; a `board.describe` request with `id` `1` and no `params`; a `board.describe` response with `id` `1` and a result of `board` `hand_rp2354b` and two channel declarations, `serial:0` of kind `usb` with `vid` 6790, `pid` 21973 and `interface` `0`, and `swd:0` of kind `self` with `interface` `6`; and the answer to a `ping` request with `id` `1` whose `params` is text instead of a map, an error response with `id` `1`, kind `invalid-params` and message `params: expected a map`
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

### Requirement: Board description result members

A `board.describe` result SHALL carry `board`, a non-empty text string naming the
board's model, and `channels`, an array of channel declarations, in that key order.
The `board` string SHALL equal the identifier the board's REPL reports. `channels`
MAY be empty, and its declarations SHALL be ordered by the locator order
`A channel locator's order` defines.

#### Scenario: The board names itself

- **WHEN** a host asks a board for its description
- **THEN** the result carries `board` whose value is the same identifier the board's REPL prints for its model

#### Scenario: A board with no channels declares an empty list

- **WHEN** a board reports no channel declarations
- **THEN** the result carries `channels` as an empty array, not an absent member

#### Scenario: Declarations follow the locator order

- **WHEN** a board declares the locators `swd:0` and `serial:0`
- **THEN** the declarations appear with `serial:0` first

### Requirement: Board description channel declaration members

Each channel declaration SHALL be a map carrying `channel`, a locator spelled as
`A channel locator's spelling` defines, and `kind`, which is `self` for an interface of
the board's own USB device or `usb` for another USB device the board carries. A `self`
declaration SHALL then carry the `interface` number it names. A `usb` declaration SHALL
then carry a non-zero `vid` and `pid`, and MAY then carry an `interface` number and a
`serial` text string.

#### Scenario: A self declaration names an interface

- **WHEN** a board declares the channel `swd:0` of kind `self`
- **THEN** the declaration carries `channel`, `kind` and the `interface` number of that channel on the board's own USB device, in that order

#### Scenario: A usb declaration names a device

- **WHEN** a board declares the channel `serial:0` of kind `usb`
- **THEN** the declaration carries `channel`, `kind`, a non-zero `vid` and a non-zero `pid`, in that order, and it may then carry the `interface` number and the `serial` string

### Requirement: A declaration's keys appear in a fixed order

A declaration's keys SHALL appear in the order `Board description channel declaration
members` lists them, and a member the board does not state SHALL be omitted rather than
sent as `null`, so that two conforming encoders produce the same bytes for one
declaration.

#### Scenario: An omitted optional member is absent

- **WHEN** a board declares a `usb` channel whose device has no unique serial
- **THEN** the declaration carries no `serial` member, rather than an empty or null one

#### Scenario: The declaration key order is fixed

- **WHEN** either end encodes a declaration that carries every member its kind allows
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
