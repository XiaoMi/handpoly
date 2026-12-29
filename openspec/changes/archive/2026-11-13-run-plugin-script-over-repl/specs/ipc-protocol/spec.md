## MODIFIED Requirements

### Requirement: A device method answers once

The daemon SHALL serve `device.status`, `device.provision`, `device.read` and `device.run` beside `device.list`. A method SHALL complete the whole board command before answering, and a daemon that does not implement one of them SHALL answer `unknown-method` without opening a port.

#### Scenario: An older daemon refuses without touching the board

- **WHEN** a client calls `device.provision` on a daemon that does not implement it
- **THEN** the answer is `unknown-method` and no port was opened for it

#### Scenario: A read is refused by an older daemon

- **WHEN** a client calls `device.read` on a daemon that predates it
- **THEN** the answer is `unknown-method` and no port was opened for it

#### Scenario: A run is refused by an older daemon

- **WHEN** a client calls `device.run` on a daemon that predates it
- **THEN** the answer is `unknown-method` and neither a control port nor a REPL port was opened for it

## ADDED Requirements

### Requirement: `device.run` answers the run's facts

`device.run` SHALL take `{hw_id}` and answer `{hw_id, source, document, script, stdout, truncated}`, where `source` is `local` or `board`, only after the script has run on that board's REPL and its exchange ended. It SHALL be served as one turn of the session the daemon already holds, SHALL add no board protocol method, and SHALL answer a failure with the structured error payload the CLI forwards.

#### Scenario: A local script answers its output

- **WHEN** a client calls `device.run` for a board whose configuration names a script, and the script prints `hello`
- **THEN** the answer carries `source: local`, the document and script paths, `stdout: "hello\n"` and `truncated: false`

#### Scenario: A board copy answers its output

- **WHEN** a client calls `device.run` for a board whose configuration it cannot resolve and the board's package holds the script
- **THEN** the answer carries `source: board` with `document` and `script` both `/product/plugin.pkg`

#### Scenario: A raised script answers a failure

- **WHEN** the script raises and the board's stderr carries the traceback
- **THEN** the answer is the structured `config-invalid` payload whose message names the source and carries the traceback, and it carries no `stdout` member

#### Scenario: The run waits for the board's queue

- **WHEN** a `device.provision` for one board is running and a client calls `device.run` for the same board
- **THEN** the run is served after the provision's turn ends, and a client asking a different board is answered without waiting
