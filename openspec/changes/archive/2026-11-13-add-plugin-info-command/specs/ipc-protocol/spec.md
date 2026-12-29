## MODIFIED Requirements

### Requirement: A device method answers once

The daemon SHALL serve `device.status`, `device.provision` and `device.read` beside `device.list`. A method SHALL complete the whole board command before answering, and a daemon that does not implement one of them SHALL answer `unknown-method` without opening a port.

#### Scenario: An older daemon refuses without touching the board

- **WHEN** a client calls `device.provision` on a daemon that does not implement it
- **THEN** the answer is `unknown-method` and no port was opened for it

#### Scenario: A read is refused by an older daemon

- **WHEN** a client calls `device.read` on a daemon that predates it
- **THEN** the answer is `unknown-method` and no port was opened for it

## ADDED Requirements

### Requirement: `device.read` answers the file the board holds

`device.read` SHALL take `{hw_id, path}` and answer `{hw_id, path, data}`, where
`data` is the file's bytes as base64, only after the `fs.get` blocks that cover
the whole file have been read on that board's session. It SHALL use the session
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
