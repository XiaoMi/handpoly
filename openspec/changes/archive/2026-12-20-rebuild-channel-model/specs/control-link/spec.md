# Spec Delta

## MODIFIED Requirements

### Requirement: Method set

Protocol version `1` SHALL define exactly six request methods — `ping`,
`board.describe`, `fs.put`, `fs.get`, `fs.list` and `fs.remove` — each answered
with one response, and no event. A request naming anything else, `diag` included,
SHALL fail as `unsupported-method`. A board SHALL report protocol `1` in every
`ping` result.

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

### Requirement: Messages a client ignores

A payload that cannot be an answer to an outstanding request — a map with no
`id`, an `id` of `0`, or an unknown method — is not an error, and a host SHALL
discard it without reporting a failure of any request. A host SHALL count such
frames. This version carries no event, so a map with `event` and `data` and no
`id` is not a message this version delivers, and is discarded the same way.

#### Scenario: An event-shaped frame is ignored

- **WHEN** a host receives a frame whose payload is a map with an unknown method and no `id`
- **THEN** it counts the frame, reports no failure and handles the next frame normally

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
- **THEN** it holds `ping.req.bin`, `pong.res.bin`, `describe.req.bin`, `describe.res.bin`, `error.res.bin`, `put.req.bin`, `put.res.bin`, `get.req.bin`, `get.res.bin`, `list.req.bin`, `list.res.bin`, `remove.req.bin`, `remove.res.bin`, `path-invalid.res.bin` and the negative `invalid-indefinite.bin`

#### Scenario: Check reproduces the vectors

- **WHEN** `generate.py --check` runs in the fixtures directory
- **THEN** it exits successfully, reports no mismatch, and prints the digest of every vector

#### Scenario: Vectors pin the field values

- **WHEN** either end encodes the pinned request or response — a `ping` request with `id` `1` and no `params`; a `pong` response with `id` `1` and a result of `protocol` `1`, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime` 4296201863 and `mp_runtime` a map whose `heartbeat` is 4242; a `board.describe` request with `id` `1` and no `params`; a `board.describe` response with `id` `1` and a result of `board` `hand_rp2354b`, the channel `serial:0` of transport `uart` on the USB endpoint of the attached device `6790:21973` interface `0`, and the channel `swd:0` of transport `uart` on the USB endpoint of the board's interface `6`; and the answer to a `ping` request with `id` `1` whose `params` is text instead of a map, an error response with `id` `1`, kind `invalid-params` and message `params: expected a map`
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

### Requirement: A channel locator's spelling

A channel locator SHALL be the text `<word>:<n>`, where `<word>` is one to
sixteen lowercase ASCII letters, digits or underscores beginning with a letter,
and `<n>` is a decimal number with no leading zero that fits an unsigned 16-bit
integer. No other text is a locator, so a reading end SHALL refuse a value that is
not one instead of naming a channel by it. The `<word>` names the channel and
carries no meaning a reading end may act on: a host SHALL NOT derive a transport,
a setting rule or a behavior from it. The spelling is the locator's whole wire
form: it travels as that text and nothing else.

#### Scenario: A locator names a kind and a number

- **WHEN** either end reads the locator `serial:4`
- **THEN** it is a locator whose word is `serial` and whose number is 4, whatever channels a board has

#### Scenario: A word beyond the original two is a locator

- **WHEN** either end reads `i2c:0`, `swo:2` or `rtt_terminal:1`
- **THEN** each is a locator, and the reading end names no behavior from its word

#### Scenario: A malformed locator is not a locator

- **WHEN** either end reads `serial:00`, `swd:01`, `serial:`, `I2C:0`, `:0`, `a:65536` or `uart:0:1`
- **THEN** it is not a locator, and the reading end refuses it rather than naming a channel by it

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
board's model, and `channels`, an array of channel declarations, in that key
order. The `board` string SHALL equal the identifier the board's REPL reports.
`channels` MAY be empty, and its declarations SHALL be ordered by the locator
order `A channel locator's order` defines.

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
`A channel locator's spelling` defines; `transport`, one of the transports this
version defines; and `endpoint`, a map, in that order. This version defines the transport `uart`. The endpoint map SHALL carry `type`, which
SHALL be `usb`; `device`, `board` for an interface of the board's own USB device
or `attached` for another USB device the board carries; and `interface`, the USB
interface number that carries the channel. An `attached` endpoint SHALL also
carry a non-zero `vid` and `pid` and MAY carry a `serial` text string, while a
`board` endpoint SHALL carry neither. The keys of an endpoint map SHALL appear in
the order this requirement lists them.

#### Scenario: A self declaration names an interface

- **WHEN** a board declares the channel `swd:0` as a UART on its own interface `6`
- **THEN** the declaration is `{"channel":"swd:0","transport":"uart","endpoint":{"type":"usb","device":"board","interface":6}}`

#### Scenario: A usb declaration names a device

- **WHEN** a board declares the channel `serial:0` as a UART on interface `0` of the device `6790:21973`
- **THEN** the declaration carries `channel`, `transport`, and an endpoint of `type` `usb`, `device` `attached`, `vid` `6790`, `pid` `21973` and `interface` `0`, in that order

#### Scenario: A transport this version does not define

- **WHEN** a board declares the transport `i2c`
- **THEN** a host of this version fails the description as untrusted, and no port of that board is opened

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
