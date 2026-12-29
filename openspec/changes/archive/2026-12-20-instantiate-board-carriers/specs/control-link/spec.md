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

- **WHEN** either end encodes the pinned request or response — a `ping` request with `id` `1` and no `params`; a `pong` response with `id` `1` and a result of `protocol` `1`, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime` 4296201863 and `mp_runtime` a map whose `heartbeat` is 4242; a `board.describe` request with `id` `1` and no `params`; a `board.describe` response with `id` `1` and a result of `board` `hand_rp2354b`, the channel `serial:0` of transport `uart` on the USB endpoint of the attached device `6790:21973` interface `0`, the channel `swd:0` of transport `uart` on the USB endpoint of the board's interface `6`, and an empty `refused` list; a `stream.open` request with `id` `2` whose `params` carry `stream` `0`; its response with `id` `2` and a result of `transport` `uart` and `frames` `bytes`; a `stream.data` frame for `stream` `0` carrying `data` `616263`; and the answer to a `ping` request with `id` `1` whose `params` is text instead of a map, an error response with `id` `1`, kind `invalid-params` and message `params: expected a map`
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

## ADDED Requirements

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
