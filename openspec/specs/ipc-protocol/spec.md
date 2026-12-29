# IPC Protocol Specification

## Purpose
Defines the local transport between the thin CLI and the resident daemon so both sides are built against one contract instead of an ad-hoc byte stream.

## Requirements

### Requirement: Newline-delimited JSON-RPC 2.0

Each message SHALL be a single JSON-RPC 2.0 object, UTF-8 encoded, terminated by `\n`; a request carrying an `id` SHALL receive exactly one response carrying the same `id`.

#### Scenario: Two requests on one connection

- **WHEN** a client writes two requests on one connection, each terminated by `\n`
- **THEN** it receives two response lines whose `id` values match the requests

#### Scenario: Unknown method

- **WHEN** a client calls a method the daemon does not implement
- **THEN** the response carries JSON-RPC error code `-32601` and a structured error payload

### Requirement: Method namespacing

Method names SHALL be namespaced by command group as `<group>.<method>`, so a group's methods stay identifiable as the CLI grows.

#### Scenario: Daemon group answers

- **WHEN** a client calls `daemon.status`
- **THEN** the daemon answers from the daemon group, not from another group's method of the same name

### Requirement: Errors carry a structured payload

A failed request SHALL answer with a JSON-RPC error whose `data` carries `kind` and `message`, plus `hint` when the daemon can name a next step; `kind` SHALL be a stable identifier that survives rewording of `message`. A protocol-level failure SHALL pair its kind with its JSON-RPC code one to one: `parse-error` with `-32700`, `invalid-request` with `-32600`, `unknown-method` with `-32601`.

#### Scenario: Failure payload shape

- **WHEN** a request fails on the daemon side
- **THEN** the response's `error.data` contains a non-empty `kind` and `message`, and `kind` does not depend on the human text

### Requirement: Concurrent clients

The daemon SHALL serve several client connections at the same time; one client's connection or lifetime SHALL NOT block another's requests. Cancelling a pending read when another operation completes SHALL NOT lose bytes already read or report a peer closure. Requests pipelined behind an ordinary running request SHALL remain ordered and SHALL NOT be discarded when that request completes.

#### Scenario: Two clients at once

- **WHEN** two clients hold connections at the same time
- **THEN** both receive their own responses, and closing one leaves the other usable

#### Scenario: Slow requests do not manufacture peer closure

- **WHEN** a connected client issues successive slow requests and the pending next-line read is cancelled as each dispatch completes
- **THEN** every request receives its own response and the connection remains usable, on both Unix sockets and Windows named pipes

#### Scenario: A partly read request survives cancellation

- **WHEN** an ordinary connection has already read a fragment of the next request without its terminating newline and the current dispatch completes
- **THEN** that fragment remains available, and completing the line causes exactly one response for the next request without lost or duplicated bytes

#### Scenario: Requests pipelined behind a running request

- **WHEN** a connected client writes several complete requests behind a running board operation
- **THEN** each request with an id receives its own response in arrival order after the earlier operation, without a discarded buffered line or duplicated request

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
- **THEN** the answer is `unknown-method` and no port was opened for it

### Requirement: `device.status` answers the CLI's status shape

`device.status` SHALL take optional parameters `{dut?}` and answer the same `{"devices":[...]}` shape as the CLI's status JSON output, sorted by `dut` then `hw_id`, each entry carrying `dut`, `hw_id`, `online`, `configured`, `reachable` and either the live members or an `error`.

#### Scenario: Status answers the CLI's shape

- **WHEN** a client calls `device.status` with no parameters
- **THEN** the result is one object whose `devices` array holds one entry per enumerated board, each with `dut`, `hw_id`, `online`, `configured`, `reachable` and either the live members or an `error`

### Requirement: `device.provision` answers after the read-back

`device.provision` SHALL take `{hw_id, path, data}` with base64 bytes and answer `{hw_id, path, size}` only after the write, the read-back and the comparison of the bytes have completed inside one turn of that board's session; a failure SHALL answer with the structured error payload the CLI forwards.

#### Scenario: Provision answers once the bytes agree

- **WHEN** a client calls `device.provision` and the board stores the bytes it was sent
- **THEN** the answer carries `hw_id`, `path` and `size`, and it is sent only after the read-back matched

### Requirement: A long request delays only its own board

A request that waits on a board SHALL NOT delay a request for another board, a request for the daemon itself, or a client connection unrelated to it.

#### Scenario: Status while another board is provisioning

- **WHEN** a `device.provision` for one board is running and a client asks for `daemon.status`, or a `device.status` whose `--dut` names a different board
- **THEN** that request is answered while the provision continues, and it does not wait for the busy board

### Requirement: `device.read` answers the file the board holds

`device.read` SHALL take `{device?, path}` and answer `{hw_id, path, data}`, where
`data` is the file's bytes as base64, only after the `fs.get` blocks covering the
whole file have been read on that board's session. `device` SHALL be a configured
alias or a `hw_id`, resolved by the rule `device.run` states. The read SHALL use
the session the daemon already holds, add no board protocol method, and answer a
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

### Requirement: device.run answers the call's facts

`device.run` SHALL take `{device?, function, args?, cwd}` and answer `{hw_id, function, source, document, script,
stdout, truncated, injected}` only after the call ran on that board's REPL and its exchanges ended.

#### Scenario: The answer names the script's origin

- **WHEN** a client reads a `device.run` answer
- **THEN** `source` is `local` or `board`, saying which copy of the script defined the function, and `injected` says whether that script was delivered during the turn

#### Scenario: A local script answers its output

- **WHEN** a client calls `device.run` for a board whose configuration names a script, and the function prints `hello`
- **THEN** the answer carries `source: local`, the document and script paths, `stdout: "hello\n"`, `truncated: false` and `injected: true`

#### Scenario: A board copy answers its output

- **WHEN** a client calls `device.run` for a board whose configuration it cannot resolve and the board's package holds the script
- **THEN** the answer carries `source: board` with `document` and `script` both `/product/plugin.pkg`

#### Scenario: An unknown parameter is refused

- **WHEN** a client sends `{hw_id, function}` instead of `{device, function}`
- **THEN** the request is refused as invalid before any turn is served, so no board is called

### Requirement: device.run selects the board

`device` SHALL be a configured alias or a `hw_id`; absent, it SHALL name the bench's only board, and the
answer's `hw_id` SHALL be the board it resolved to.

#### Scenario: An alias names the board

- **WHEN** a client calls `device.run` with `device` set to a configured alias
- **THEN** the call runs on the board that alias claims and the answer carries that board's `hw_id`

#### Scenario: An absent selector answers the only board

- **WHEN** a client omits `device` and exactly one board enumerates a control port
- **THEN** the call runs on that board and the answer carries its `hw_id`

#### Scenario: A selector that names nothing is a domain failure

- **WHEN** a client calls `device.run` with a `device` that is neither a configured alias nor an enumerated `hw_id`
- **THEN** the answer is the structured `channel-not-found` payload naming the selector, with no `hw_id` member

### Requirement: device.run renders args as Python literals

`args` SHALL be an optional array of JSON scalars
(`null`, boolean, 64-bit signed integer, finite floating-point number, or string), omitted or empty when
no arguments are passed, and rendered by the daemon into Python literals for the REPL call.

#### Scenario: Positional scalar arguments reach the called function

- **WHEN** a client calls `device.run` with `function: "add"` and `args: [2, 3]`, and `add(a, b)` prints `a + b`
- **THEN** the call runs `add(2, 3)` on the board's REPL and the answer carries `function: "add"` and `stdout: "5\n"`

#### Scenario: A non-scalar argument is refused

- **WHEN** a client sends `args` containing a JSON array or object
- **THEN** the request is refused as `invalid-request` before any turn is served, so no board is called

### Requirement: device.run is one turn of the held session

`device.run` SHALL be one turn of the session the daemon holds, add no board protocol method, and answer
failures with the payload the CLI forwards.

#### Scenario: A second call reports the state it kept

- **WHEN** a client calls `device.run` twice for one board with the same function and unchanged script bytes
- **THEN** the second answer carries `injected: false` and the function's output from the state the first call built

#### Scenario: A raised script answers a failure

- **WHEN** the delivered script raises, or the called function does
- **THEN** the answer is the structured `config-invalid` payload whose message names the script for a failed delivery and the function for a failed call, carrying the board's traceback, and it carries no `stdout` member

#### Scenario: The run waits for the board's queue

- **WHEN** a `device.provision` for one board is running and a client calls `device.run` for the same board
- **THEN** the run is served after the provision's turn ends, and a client asking a different board is answered without waiting

### Requirement: Connect outcomes separate a missing daemon from a failed transport
A client's connection attempt SHALL report a missing daemon when the endpoint is absent or refuses the connection, and SHALL report `ipc-unavailable` with its detail for every other failure: a connect the endpoint denies, a socket the environment forbids the client to create, an endpoint that exists but cannot be used, or a Windows pipe whose instances stay in use for the whole of that attempt's own budget. A connect that fails as `ipc-unavailable` SHALL NOT be a reason to start another daemon.

#### Scenario: No daemon owns the endpoint

- **WHEN** nothing listens on the resolved Unix socket - no socket path exists, or the connect is refused - or no named pipe of the resolved name exists on Windows
- **THEN** the attempt reports that no daemon is running, and the command that needed one follows its own lazy-start rule

#### Scenario: Every pipe instance is in use

- **WHEN** a Windows client connects while every instance of the daemon's pipe is already serving a connection, and none frees within that attempt's own budget - 5 s for a command request, 250 ms for one readiness attempt
- **THEN** that attempt reports `ipc-unavailable` naming the pipe, without starting a second daemon and without claiming no daemon is running

#### Scenario: A busy pipe during a start is retried, not reported

- **WHEN** a readiness attempt meets a pipe whose instances are all in use, after the command's own pre-start probe already found the endpoint free
- **THEN** that attempt ends within its 250 ms budget without an error of its own, the startup wait keeps probing until its own bound, and the start ends only on the startup timeout that names the endpoint and the log - never on one attempt's transport failure

#### Scenario: A pipe that is already busy when the command starts

- **WHEN** the endpoint's pipe is already in use when a command that would start a daemon probes it
- **THEN** that probe reports `ipc-unavailable` after its own budget, naming the pipe, and no daemon is started, because a transport failure is never a reason to start one

#### Scenario: A connect is denied

- **WHEN** the endpoint exists but the connect is denied, as when another user started the daemon
- **THEN** the command fails as `ipc-unavailable` naming the endpoint and saying the daemon was started by another user, rather than reporting that no daemon is running

#### Scenario: The environment forbids Unix sockets

- **WHEN** on Unix the client cannot create a socket at all, as under a sandbox that blocks Unix sockets
- **THEN** the command fails as `ipc-unavailable` with a hint that this environment forbids Unix sockets and the daemon has to be reached from outside it, rather than a hint pointing at the daemon log

### Requirement: Endpoint lives in the state directory
The IPC endpoint SHALL be `<state directory>/daemon.sock` on Unix, where the state directory is `$HOME/.local/state/hand`, readable and writable by that user alone; on Windows a local named pipe named only from the state directory, created with the platform's default security descriptor. No ownership comparison SHALL gate either, and no runtime directory SHALL be consulted.

#### Scenario: A set runtime directory is ignored

- **WHEN** a daemon runs on Unix with `XDG_RUNTIME_DIR` set
- **THEN** the socket exists at `<state directory>/daemon.sock` with mode `0600`, and nothing is created under `XDG_RUNTIME_DIR` or `/tmp`

#### Scenario: Endpoint path exceeds the platform limit

- **WHEN** the socket path under the user's state directory is longer than the platform allows
- **THEN** the daemon does not start and the command reports `ipc-unavailable` naming that path and saying the state directory is what must be shorter, instead of failing deep inside a socket call

#### Scenario: Endpoint follows the state directory on Windows

- **WHEN** a daemon runs on Windows
- **THEN** it answers a named pipe whose name is derived from its state directory, the pipe is created with the platform's default security descriptor (the creating user plus administrators), and neither `XDG_RUNTIME_DIR` nor `HOME` names a different endpoint
