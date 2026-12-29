# Spec Delta

## MODIFIED Requirements

### Requirement: device.run answers the call's facts

`device.run` SHALL take `{device?, function, args?, cwd}` and answer `{hw_id, function, source, document, script,
stdout, truncated, injected}` only after the call ran on that board's REPL and its exchanges ended.
`device` SHALL be a configured alias or a `hw_id`; absent, it SHALL name the bench's only board, and the
answer's `hw_id` SHALL be the board it resolved to. `args` SHALL be an optional array of JSON scalars
(`null`, boolean, 64-bit signed integer, finite floating-point number, or string), omitted or empty when
no arguments are passed, and rendered by the daemon into Python literals for the REPL call. It SHALL be
one turn of the session the daemon holds, add no board protocol method, and answer failures with the
payload the CLI forwards.

#### Scenario: The answer names the script's origin

- **WHEN** a client reads a `device.run` answer
- **THEN** `source` is `local` or `board`, saying which copy of the script defined the function, and `injected` says whether that script was delivered during the turn

#### Scenario: A local script answers its output

- **WHEN** a client calls `device.run` for a board whose configuration names a script, and the function prints `hello`
- **THEN** the answer carries `source: local`, the document and script paths, `stdout: "hello\n"`, `truncated: false` and `injected: true`

#### Scenario: A board copy answers its output

- **WHEN** a client calls `device.run` for a board whose configuration it cannot resolve and the board's package holds the script
- **THEN** the answer carries `source: board` with `document` and `script` both `/product/plugin.pkg`

#### Scenario: Positional scalar arguments reach the called function

- **WHEN** a client calls `device.run` with `function: "add"` and `args: [2, 3]`, and `add(a, b)` prints `a + b`
- **THEN** the call runs `add(2, 3)` on the board's REPL and the answer carries `function: "add"` and `stdout: "5\n"`

#### Scenario: A second call reports the state it kept

- **WHEN** a client calls `device.run` twice for one board with the same function and unchanged script bytes
- **THEN** the second answer carries `injected: false` and the function's output from the state the first call built

#### Scenario: A raised script answers a failure

- **WHEN** the delivered script raises, or the called function does
- **THEN** the answer is the structured `config-invalid` payload whose message names the script for a failed delivery and the function for a failed call, carrying the board's traceback, and it carries no `stdout` member

#### Scenario: The run waits for the board's queue

- **WHEN** a `device.provision` for one board is running and a client calls `device.run` for the same board
- **THEN** the run is served after the provision's turn ends, and a client asking a different board is answered without waiting

#### Scenario: An alias names the board

- **WHEN** a client calls `device.run` with `device` set to a configured alias
- **THEN** the call runs on the board that alias claims and the answer carries that board's `hw_id`

#### Scenario: An absent selector answers the only board

- **WHEN** a client omits `device` and exactly one board enumerates a control port
- **THEN** the call runs on that board and the answer carries its `hw_id`

#### Scenario: An unknown parameter is refused

- **WHEN** a client sends `{hw_id, function}` instead of `{device, function}`
- **THEN** the request is refused as invalid before any turn is served, so no board is called

#### Scenario: A non-scalar argument is refused

- **WHEN** a client sends `args` containing a JSON array or object
- **THEN** the request is refused as `invalid-request` before any turn is served, so no board is called

#### Scenario: A selector that names nothing is a domain failure

- **WHEN** a client calls `device.run` with a `device` that is neither a configured alias nor an enumerated `hw_id`
- **THEN** the answer is the structured `channel-not-found` payload naming the selector, with no `hw_id` member
