# Spec Delta

## MODIFIED Requirements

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
