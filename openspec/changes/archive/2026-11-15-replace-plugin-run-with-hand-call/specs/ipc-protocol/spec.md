## RENAMED Requirements

- FROM: `### Requirement: `device.run` answers the run's facts`
- TO: `### Requirement: device.run answers the call's facts`

## MODIFIED Requirements

### Requirement: device.run answers the call's facts

`device.run` SHALL take `{hw_id, function}` and answer `{hw_id, function, source, document, script,
stdout, truncated, injected}`, where `source` is `local` or `board` and `injected` says whether the
script was delivered during that turn, only after the call ran on that board's REPL and its exchanges
ended. It SHALL be served as one turn of the session the daemon already holds, SHALL add no board
protocol method, and SHALL answer a failure with the structured error payload the CLI forwards.

#### Scenario: A local script answers its output

- **WHEN** a client calls `device.run` for a board whose configuration names a script, and the function prints `hello`
- **THEN** the answer carries `source: local`, the document and script paths, `stdout: "hello\n"`, `truncated: false` and `injected: true`

#### Scenario: A board copy answers its output

- **WHEN** a client calls `device.run` for a board whose configuration it cannot resolve and the board's package holds the script
- **THEN** the answer carries `source: board` with `document` and `script` both `/product/plugin.pkg`

#### Scenario: A second call reports the state it kept

- **WHEN** a client calls `device.run` twice for one board with the same function and unchanged script bytes
- **THEN** the second answer carries `injected: false` and the function's output from the state the first call built

#### Scenario: A raised script answers a failure

- **WHEN** the delivered script raises, or the called function does
- **THEN** the answer is the structured `config-invalid` payload whose message names the script for a failed delivery and the function for a failed call, carrying the board's traceback, and it carries no `stdout` member

#### Scenario: The run waits for the board's queue

- **WHEN** a `device.provision` for one board is running and a client calls `device.run` for the same board
- **THEN** the run is served after the provision's turn ends, and a client asking a different board is answered without waiting
