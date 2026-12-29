## MODIFIED Requirements

### Requirement: Live board status

`hand device status [--dut <DUT>] [--json]` SHALL report one live reading per enumerated HAND board, taken by asking the resident daemon for one `device.status` request and letting the daemon exchange one `ping` on the control session it holds for that board. The command SHALL make sure a daemon answers, starting one when none does, and SHALL NOT open a control port itself. `--dut` SHALL select one board by configured alias or enumerated `hw_id`, and SHALL also report a configured DUT whose board is not enumerated. The command SHALL run no periodic probe and keep no cache of readings; it SHALL render the entries the daemon answered, sort them by `dut` then `hw_id`, and derive its exit code from them. A failure to reach or start the daemon SHALL keep the lifecycle kind that describes it.

#### Scenario: One reading per online board

- **WHEN** two HAND boards enumerate and the command runs without `--dut`
- **THEN** its result holds both boards, each with one exchange performed against its own port

#### Scenario: The DUT is selected

- **WHEN** the command runs with `--dut` naming a configured alias
- **THEN** its result holds that one board, reported under that alias

#### Scenario: The named board is not connected

- **WHEN** `--dut` names a configured DUT whose board does not enumerate
- **THEN** the result holds that entry with `online` false and `reachable` false

#### Scenario: The selector matches nothing

- **WHEN** `--dut` names neither a configured alias nor an enumerated `hw_id`
- **THEN** the command fails as `channel-not-found` with a hint naming both spellings it accepts, and prints no result

#### Scenario: Nothing is polled or cached

- **WHEN** the command runs twice with no change on the bench
- **THEN** each request performs its own `ping` on the session the daemon already holds, the report is not served from a stored reading, and nothing was polled in between

### Requirement: `device provision` uploads a plugin package

`hand device provision --from <FILE> --device <HW_ID> [--json]` SHALL validate the template and plugin with the same rules as `device setup`, build the product plugin package, and then ask the resident daemon to publish it: one `device.provision` request carrying the hardware ID, the path `/product/plugin.pkg` and the package bytes, which the daemon completes as one operation - `fs.put`, then `fs.get`, then a comparison of the bytes. The command SHALL make sure a daemon answers, starting one when none does, SHALL open no control port itself, and SHALL write no host configuration. It SHALL report one object with `dut`, `hw_id`, `path` and integer `size`, where `dut` is the template's alias and the other three come from the daemon's answer.

#### Scenario: A valid template is provisioned

- **WHEN** a valid template and hardware ID are given and that board has a control port
- **THEN** the daemon uploads `/product/plugin.pkg` for it, reads the same bytes back, the command exits `0`, and it reports the alias, hardware ID, path and size

#### Scenario: The binding is not installed

- **WHEN** `device provision` succeeds
- **THEN** the configuration directory keeps exactly the files it had, because `device setup` owns the binding

#### Scenario: No daemon is started

- **WHEN** `device provision` runs while a daemon already answers the endpoint
- **THEN** that daemon serves the request and no second daemon process is created

#### Scenario: Default output

- **WHEN** the same provision runs without `--json`
- **THEN** stdout carries the alias, hardware ID, path and size as readable text, not JSON

### Requirement: Provisioning failures are distinguishable

A template or plugin fault SHALL fail as `config-invalid` before a daemon is asked; a missing control port, failed open or exchange, refused put or byte mismatch SHALL fail as `device-provision-failed` carrying the daemon's message; a USB enumeration failure SHALL remain `device-discovery-failed`. A board-facing failure SHALL leave stdout empty and name the board and `/product/plugin.pkg`. A failure to reach or start the daemon SHALL keep the lifecycle kind that describes it.

#### Scenario: The board does not enumerate

- **WHEN** no control port projects for the given hardware ID
- **THEN** the command fails as `device-provision-failed` and names the hardware ID

#### Scenario: The board refuses the package

- **WHEN** the board answers the put with an error
- **THEN** the command fails as `device-provision-failed`, carries the board's message, and reports no success

#### Scenario: The read-back differs

- **WHEN** the bytes read back with `fs.get` differ from the built package
- **THEN** the command fails as `device-provision-failed` and names the path

#### Scenario: The template is broken

- **WHEN** the template does not parse or its plugin does not resolve
- **THEN** the command fails as `config-invalid` before any daemon request is sent

#### Scenario: The daemon cannot be started

- **WHEN** `device status` or `device provision` cannot reach a daemon and cannot start one
- **THEN** the command fails with the lifecycle kind that names why, such as `daemon-start-timeout` or `ipc-unavailable`, and stdout stays empty

## ADDED Requirements

### Requirement: One control session per board

The daemon SHALL hold at most one control-link session per board `hw_id`, opened by the first request that needs that board and kept open while the board stays usable: not closed when the request ends, not closed while idle, and closed by no timeout. While a session is held the daemon owns that port, so another host process opening it fails. `hand daemon stop` SHALL close every session and free every port it held.

#### Scenario: The session outlives the command

- **WHEN** `hand device status` finishes and `hand device status` runs again for the same board
- **THEN** the second reading uses the session the daemon already holds, and no second open of that port happens

#### Scenario: Stopping frees the ports

- **WHEN** `hand daemon stop` runs while sessions are held
- **THEN** every session is closed, and the ports can be opened by another process afterwards

### Requirement: Requests for one board are serialized

Requests for one board SHALL be served one at a time in arrival order, and a request for one board SHALL NOT delay a request for a different board.

#### Scenario: Requests for one board queue

- **WHEN** two requests for the same board are issued while the first is running
- **THEN** the second waits for the first to finish, and neither interleaves with the other

#### Scenario: Another board does not wait

- **WHEN** a request for one board is running and a request for a different board arrives
- **THEN** the second board's request is served without waiting for the first

### Requirement: A lost board is dropped, not repaired

A session whose port disappears, whose open or exchange fails, or whose fresh enumeration answers a different port for the same `hw_id` SHALL be closed and forgotten. The request that observed it SHALL fail with its existing kind, and the next request for that board SHALL enumerate again and open a new session. No exchange SHALL be retried or replayed inside a request that failed.

#### Scenario: An unplug ends the session

- **WHEN** a board is unplugged while its session is held and a request for it is issued
- **THEN** the request reports the board as unreachable or fails as `device-provision-failed`, and the session is gone

#### Scenario: A replug is a new session

- **WHEN** a board comes back on a different port for the same `hw_id` and a request for it is issued
- **THEN** the daemon opens the newly enumerated port instead of reusing the old handle

#### Scenario: A failed write is not replayed

- **WHEN** an `fs.put` fails midway through a provision
- **THEN** the request fails, no block is re-sent, and re-running the command is the recovery

### Requirement: The CLI sets no deadline of its own

`hand device status` and `hand device provision` SHALL NOT impose a deadline of their own on their request, whether it is queued or running; the daemon SHALL bound each board exchange with the link's per-exchange budget.

#### Scenario: A client clock does not decide

- **WHEN** a board is slow enough that a provision outlives any client-side budget
- **THEN** the command keeps waiting while each exchange stays within the link's budget, and it fails only on an exchange that does not

### Requirement: A disconnected client stops nothing it started

When a client disconnects, work it queued that has not started SHALL be abandoned without touching the board, and a started `device.provision` SHALL run to completion - write, read-back, comparison - its answer going to nobody. Nothing SHALL be retried automatically.

A command that exits before its answer SHALL NOT be treated as evidence of success or failure: the outcome SHALL be confirmed by repeating the command, which writes the same bytes again and compares the read-back.

#### Scenario: Queued work is abandoned

- **WHEN** a client sends a request for a board whose session is busy, then disconnects before the request starts
- **THEN** the request is dropped without touching the board

#### Scenario: A started provision finishes

- **WHEN** a client disconnects while its `device.provision` is between blocks
- **THEN** the daemon finishes the write, the read-back and the comparison, and no second write of the same package follows from the disconnect

#### Scenario: An exited command proves nothing

- **WHEN** a provision's command exits while the daemon is still writing
- **THEN** neither success nor failure is reported to anyone, and re-running the command confirms the result by writing the same bytes and comparing the read-back

### Requirement: A daemon that predates the methods is reported

`hand device status` and `hand device provision` SHALL report a daemon that answers `unknown-method` as `ipc-unavailable`, naming the method, with a hint that reaches a daemon able to serve it.

#### Scenario: An older daemon answers

- **WHEN** the running daemon does not implement `device.status` or `device.provision`
- **THEN** the command fails as `ipc-unavailable`, names the method the daemon does not implement, and hints at stopping the daemon so the next command starts this build's
