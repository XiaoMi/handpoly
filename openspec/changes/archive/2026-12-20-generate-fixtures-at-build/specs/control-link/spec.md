# Spec Delta

## MODIFIED Requirements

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

- **WHEN** either end encodes the pinned request or response — a `ping` request with `id` `1` and no `params`; a `pong` response with `id` `1` and a result of `protocol` `1`, `firmware` `0.1.0+fixture`, `hw_id` `DD8FF4B190955835`, `uptime` 4296201863 and `mp_runtime` a map whose `heartbeat` is 4242; a `board.describe` request with `id` `1` and no `params`; a `board.describe` response with `id` `1` and a result of `board` `hand_rp2354b`, the channel `serial:0` of transport `uart` on the USB endpoint of the attached device `6790:21973` interface `0`, the channel `swd:0` of transport `uart` on the USB endpoint of the board's interface `6`, and an empty `refused` list; a `stream.open` request with `id` `2` whose `params` carry `stream` `0`; its response with `id` `2` and a result of `transport` `uart` and `frames` `bytes`; a `stream.data` frame for `stream` `0` carrying `data` `616263`; and the answer to a `ping` request with `id` `1` whose `params` is text instead of a map, an error response with `id` `1`, kind `invalid-params` and message `params: expected a map`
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

The control-link definition and its canonical fixtures SHALL live only in this repository: `openspec/specs/control-link/spec.md` is authoritative, and `scripts/generate-control-link-fixtures.py` with its pinned values is the sole source of fixture bytes, while `openspec/fixtures/control-link/` holds the vectors' README. Firmware development, host tests and integration SHALL generate the bytes from that path; there is no copy of the definition, committed binary fixture or snapshot to keep in step.

#### Scenario: The firmware side reads this repository

- **WHEN** firmware development, integration or tests need the protocol or the byte vectors
- **THEN** they read the definition at its authoritative path and generate the bytes from this repository's generator, with no copy or snapshot step

#### Scenario: A fixture change reaches both ends

- **WHEN** the pinned values or generator in this repository change
- **THEN** host and firmware tests generate the new bytes from the same source, with nothing to re-sync

## ADDED Requirements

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
