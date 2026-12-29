# Spec Delta

## ADDED Requirements

### Requirement: The file methods are dispatched

A request whose `method` is `fs.put`, `fs.get`, `fs.list` or `fs.remove` SHALL
reach the file-store handler and SHALL NOT be answered `unsupported-method`. Every
other method this firmware does not implement SHALL keep answering
`unsupported-method`.

#### Scenario: A file request reaches the store

- **WHEN** a request names `fs.list` with no parameters
- **THEN** its answer is a result carrying `entries`, not `unsupported-method`

#### Scenario: An unimplemented method still refuses

- **WHEN** a request names a method outside this firmware's set
- **THEN** the answer is `unsupported-method` with the request's id

### Requirement: A map key has one of three types

A key of a map this version walks — the envelope and `params` — SHALL be text, a
byte string or an integer. A key of another type there — `null`, a boolean, an
array, a map — SHALL make the frame `malformed-frame` with `id` 0 on its first
occurrence, whether the key is defined or not. A map this version does not walk is
not inspected at all, so a key type inside it decides nothing.

#### Scenario: A key of another type is a malformed frame

- **WHEN** a request carries `params` with a `null` key
- **THEN** the answer is `malformed-frame` with `id` 0, and no method runs

#### Scenario: The three key types are still ignored when undefined

- **WHEN** a request carries `params` with a text, a byte string and an integer key, none of them one this version defines
- **THEN** all three are ignored and the request is answered as if they were absent

### Requirement: A block's data is a byte string

A `fs.put` request's `data` SHALL be decoded as a byte string of at most 4096
bytes, and a `fs.get` result's `data` SHALL be written as a byte string. The
payload subset SHALL admit a byte string inside `params` for this purpose.

#### Scenario: A maximum block is decoded

- **WHEN** a request carries 4096 bytes of `data` inside `params`
- **THEN** it is decoded and its bytes reach the store unchanged

#### Scenario: A block larger than one sector is refused

- **WHEN** a request carries 4097 bytes of `data`
- **THEN** the answer is `invalid-params` and the store is not touched

### Requirement: A file request is checked before the store is touched

Parameters SHALL be validated in this order: the path against the wire format's
grammar, including that its bytes are valid UTF-8, then the numeric bounds, then the transfer's state in the store. A path
that violates the grammar SHALL be answered `path-invalid`; a numeric value out of
range or inconsistent with the transfer SHALL be answered `invalid-params`; a read
of a path that holds no published file SHALL be answered `path-unknown`. None of
these answers SHALL change what the store holds.

#### Scenario: A bad path never reaches the store

- **WHEN** a request carries `/product/../board/alias`
- **THEN** the answer is `path-invalid`, and no sector is erased, programmed or marked

#### Scenario: The path-invalid answer is the vector's bytes

- **WHEN** a request carrying the vector's own id 5 names `/product//alias`
- **THEN** the answer is the wire format's `path-invalid.res.bin` frame byte for byte, so its message names the path and the rule it broke

#### Scenario: A refused number changes nothing

- **WHEN** a `fs.get` request asks for `len` 4097, or a `fs.put` block arrives out of order
- **THEN** the answer is `invalid-params` and no store state changes

#### Scenario: Reading an absent path

- **WHEN** a `fs.get` request names a path with no published file
- **THEN** the answer is `path-unknown`

### Requirement: A result is written only after its write completed

A `fs.put` result SHALL be written after the block's bytes are in flash and the
catalog state that follows from them is recorded, so a host that receives
`complete` true holds a published file on the board.

#### Scenario: Complete means durable

- **WHEN** a host receives `complete` true for a transfer's last block
- **THEN** the file is readable at the declared size before the next request is answered

#### Scenario: A block the store cannot write is answered, not reported as written

- **WHEN** the store cannot write a block's sectors
- **THEN** the answer is `store-full` with a message naming the address, and it carries no `next_offset`

### Requirement: A block-sized answer fits the output arena

A `fs.get` answer carrying 4096 data bytes SHALL be queued whole in the output
arena, so the host never receives a truncated block for a request the firmware
accepted.

#### Scenario: One maximum block is answered whole

- **WHEN** a `fs.get` request reads 4096 bytes of a published file
- **THEN** the answer is one frame of at most 4608 bytes and carries all 4096 bytes

#### Scenario: A listing cannot overflow the arena

- **WHEN** `fs.list` answers with every entry the store holds
- **THEN** the answer is one frame of at most 4608 bytes, because the store's sixteen entries and 128-byte paths cannot exceed it

### Requirement: A file request is answered inside the exchange budget

A request that erases flash SHALL still be answered within the one-second exchange
budget of the wire format, so a host does not see a timeout where a slow write
happened.

#### Scenario: A block that erases still answers in time

- **WHEN** a `fs.put` block arrives for a sector that must be erased first
- **THEN** its answer is written before the exchange budget of one second expires

#### Scenario: The session continues after a slow write

- **WHEN** a put block's answer has been written after an erase
- **THEN** the next request on the same session is answered normally, with its own id

## MODIFIED Requirements

### Requirement: Answering does not depend on the second core

Every answer SHALL be produced in core 0's io task, from values that task can read
without entering the virtual machine or waiting on the second core. A second core
that is stalled or hung SHALL NOT delay or prevent an answer, except for an answer
whose request writes flash: that one stops the second core first, waits at most 100 ms
in each of a handshake's two phases and 200 ms per handshake, makes at most three
handshakes, and answers `store-full` publishing nothing when an acknowledgement does
not come.

#### Scenario: A hung second core still gets answers
- **WHEN** the second core stops running and a host pings the board
- **THEN** the answer is written

#### Scenario: A write gives up instead of waiting forever
- **WHEN** during a `fs.put` the device layer reports a safe-zone phase that was not acknowledged within its 100 ms bound
- **THEN** that block is answered `store-full` naming the address, nothing is published, and the next request is answered normally
