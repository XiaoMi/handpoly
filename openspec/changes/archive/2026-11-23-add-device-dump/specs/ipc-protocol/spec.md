# Spec Delta

## MODIFIED Requirements

### Requirement: `device.read` answers the file the board holds

`device.read` SHALL take `{device?, path}` and answer `{hw_id, path, data}`, where
`data` is the file's bytes as base64, only after the `fs.get` blocks that cover
the whole file have been read on that board's session. `device` SHALL be a
configured alias or a `hw_id`; absent, it SHALL name the bench's only board, and
the answer's `hw_id` SHALL be the board it resolved to by the rule `device.run`
states. A member this shape does not declare, `hw_id` above all, SHALL be refused
as `invalid-request` before any turn is served. It SHALL use the session
the daemon already holds, SHALL add no board protocol method, and SHALL answer a
failure with the structured error payload the CLI forwards.

#### Scenario: A published file answers its bytes

- **WHEN** a client calls `device.read` for `/product/plugin.pkg` on a board that stores it
- **THEN** the answer carries `hw_id`, `path` and the file's bytes, and it is sent only after the last `fs.get` block arrived

#### Scenario: The read waits for the board's queue

- **WHEN** a `device.provision` for one board is running and a client calls `device.read` for the same board
- **THEN** the read is served after the provision's turn ends, and a client asking a different board is answered without waiting

#### Scenario: Nothing is published

- **WHEN** a client reads a path the board has no file at
- **THEN** the answer is the structured `config-invalid` payload that names the path, and it carries no partial bytes

#### Scenario: An absent selector reads the only board

- **WHEN** a client calls `device.read` with `{path}` only and exactly one board enumerates a control port
- **THEN** the file is read from that board and the answer carries its `hw_id`

#### Scenario: An alias names the board

- **WHEN** a client calls `device.read` with `device` set to a configured alias
- **THEN** the file is read from the board that alias claims and the answer carries that board's `hw_id`

#### Scenario: An unknown member is refused

- **WHEN** a client sends `{hw_id, path}` instead of `{device, path}`
- **THEN** the request is refused as invalid before any turn is served, so no board is read
