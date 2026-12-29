# device-management Specification

## Purpose

Gives callers a stable way to discover configured and implicit DUTs by each board's unique hardware identity, without requiring product plugins or a board control-link exchange.

## Requirements

### Requirement: Stable device identity

Every device reported by `hand device list` SHALL contain exactly `dut`, `hw_id`, `online` and `configured`. `hw_id` SHALL be the board's unique 16-uppercase-hex-digit USB serial; `online` SHALL describe board enumeration, not physical DUT presence.

#### Scenario: JSON device shape

- **WHEN** `hand device list --json` reports a device
- **THEN** its entry has exactly the string fields `dut` and `hw_id` and boolean fields `online` and `configured`

#### Scenario: Physical DUT is absent

- **WHEN** a board enumerates but no physical DUT is attached to it
- **THEN** the board is still reported online and no physical-presence field is invented

### Requirement: `device setup` settles the host rules first

`hand device setup [--from <FILE>] --device <HW_ID> [--json]` SHALL validate the hardware
ID, the source product document and its package before touching a board. `--device` SHALL
be exactly 16 uppercase hexadecimal digits and required; `--from` SHALL default to
`.hand/plugin.json` under the requesting CLI's working directory. No alias or host binding
SHALL be validated or installed.

#### Scenario: Hardware ID is malformed

- **WHEN** `--device` is short, lowercase, or not hexadecimal
- **THEN** the argument parser rejects the invocation before any file is read

#### Scenario: Explicit alias is malformed

- **WHEN** `--alias` is supplied, regardless of its value
- **THEN** the argument parser rejects the removed flag with exit `2`, without a publish

### Requirement: A failed setup writes nothing

Setup SHALL write no local binding, configuration directory or temporary binding file on
any path. A failure before publish SHALL leave the board's package unchanged. A board-side
publish or comparison failure SHALL keep its existing failure kind; no local write follows.

#### Scenario: Plugin does not resolve

- **WHEN** the product document named by `--from` cannot be read
- **THEN** setup fails before any daemon request, creates no configuration directory and leaves the board's package untouched

#### Scenario: Interrupted before completion

- **WHEN** the setup process is killed before completion
- **THEN** no binding or temporary binding file is left, because no local install is attempted

#### Scenario: A refused put leaves the binding as it was

- **WHEN** the board answers the put with an error
- **THEN** the command fails as `device-provision-failed`, and existing orphan host files remain untouched

### Requirement: A confirmed publish is never rolled back

After the daemon confirms matching read-back bytes, the board SHALL keep that package.
There SHALL be no local binding-write step whose failure could turn a confirmed publish
into a configuration failure or trigger a rollback.

#### Scenario: The host write fails after the board confirmed

- **WHEN** bytes were published and read back identical while the old host identity directory is unwritable
- **THEN** setup still succeeds without writing there, and the board keeps the confirmed package

### Requirement: Setup output

With `--json`, setup SHALL print exactly `dut`, `hw_id`, `path` and `size`, in that order:
the first three are strings and the last an integer. Default output SHALL render the same
four values as readable text. `dut` SHALL be the source document's `model`, `hw_id` the
requested board, and `path`/`size` the confirmed publish answer. No `file` member SHALL
remain, and stdout SHALL stay empty until every step succeeds.

#### Scenario: JSON output

- **WHEN** `hand device setup --device 05B8FFD649769855 --json` succeeds from a product directory
- **THEN** stdout is one object with exactly `dut`, `hw_id`, `path` `/product/plugin.pkg` and integer `size`

#### Scenario: Default output

- **WHEN** the same publish runs without `--json`
- **THEN** stdout carries the same four values as readable text, not JSON

#### Scenario: A failure prints nothing

- **WHEN** any step fails
- **THEN** stdout stays empty and the object is never partially printed

### Requirement: Setup success confirms the package, not live board carriers

A successful `device setup` SHALL mean the package was written and verified, not
that new board-carrier channels are usable. Its output and user documentation
SHALL state that adding or changing a board carrier requires a board restart.
Guidance SHALL use stderr, preserving the existing four-field stdout result and
its success/failure contract.

#### Scenario: A confirmed publish still needs a board restart

- **WHEN** setup successfully writes and verifies a package that adds or changes a board carrier
- **THEN** the command exits `0`, reports the confirmed package, and explains on stderr that the board must restart for the carrier change to take effect, without claiming the channel is already usable

#### Scenario: JSON output retains its shape

- **WHEN** the same successful setup runs with `--json`
- **THEN** stdout is still exactly one object with `dut`, `hw_id`, `path` and integer `size`, and publication/restart guidance appears on stderr rather than as a new result field or extra stdout text

#### Scenario: The user documentation separates publication from usability

- **WHEN** a user follows the documented setup procedure to add or change a board carrier
- **THEN** the procedure explains that setup verifies the package, a board restart is required, and a carrier the firmware refuses after that restart is not a usable channel

### Requirement: Configured and implicit discovery

Discovery SHALL include one entry per enumerated HAND board. A board whose cached package
validated uses its package's `model` as `dut` and reports `configured` true; any other board
forms an implicit DUT with `dut` equal to `hw_id` and `configured` false. No host file SHALL
contribute an entry, and a board that does not enumerate SHALL NOT be listed.

#### Scenario: Unconfigured board is connected

- **WHEN** board `05B8FFD649769855` enumerates and publishes no valid package
- **THEN** the list contains `{ "dut": "05B8FFD649769855", "hw_id": "05B8FFD649769855", "online": true, "configured": false }`

#### Scenario: Configured board is offline

- **WHEN** a board that published a package does not enumerate
- **THEN** the list does not contain it, because nothing on the host declares a board

#### Scenario: Configured online board is not duplicated

- **WHEN** a board's control interface enumerates and its cached package validated
- **THEN** one entry reconciles the package's `model` and the hardware identity, with no
  per-interface duplicates

### Requirement: Deterministic discovery results

`hand device list` SHALL sort entries by `dut`, then `hw_id`. Its default output SHALL be a table with `DUT`, `HW_ID`, `ONLINE` and `SOURCE`; JSON output SHALL be one object with a `devices` array. An empty successful result SHALL exit `0`.

#### Scenario: No devices are available

- **WHEN** no configured DUTs or enumerated unconfigured boards exist
- **THEN** JSON output is `{"devices":[]}`, the default output says no devices were found, and the command exits `0`

#### Scenario: Results are reordered by the host

- **WHEN** the operating system returns the same boards in a different enumeration order
- **THEN** output remains sorted by `dut` and then `hw_id`, using `configured`/`implicit` for `SOURCE` and `yes`/`no` for `ONLINE`

### Requirement: Discovery is independent of board control

`hand device list` SHALL obtain fields from USB metadata and the existing RAM package
cache, without performing a request-triggered control read or consulting host identity
files. The independent enumeration cache-fill trigger MAY already have read the board.
USB enumeration failure SHALL be `device-discovery-failed` and produce no partial stdout.

#### Scenario: Control link cannot be opened

- **WHEN** a board's control interface enumerates but another process has opened its serial device
- **THEN** discovery still reports the board from USB metadata, using whatever cache entry is available

#### Scenario: USB enumeration fails

- **WHEN** the host cannot complete USB serial metadata enumeration
- **THEN** the command exits non-zero as `device-discovery-failed` and emits no partial device list

### Requirement: Device discovery IPC

The daemon SHALL expose parameter-free `device.list`, enumerate USB metadata on each
request, and derive published configuration from its RAM cache. It SHALL NOT reload a host
identity directory. The successful result SHALL keep the `{"devices":[...]}` shape.

#### Scenario: Discovery follows a hotplug

- **WHEN** a board enumerates after an earlier `device.list` request
- **THEN** the next request includes it without a daemon restart, with configuration determined by the current cache

#### Scenario: Discovery follows a configuration change

- **WHEN** a confirmed publish replaces an attached board's cached package
- **THEN** the next list names it by that package's `model` and reports `configured` true, without reading a host binding

### Requirement: Control port projection

Discovery SHALL expose, beside each enumerated board's `hw_id`, an operating-system port name for
that board, derived from one enumeration with the filters it already applies; when several ports
report one `hw_id`, the answer SHALL be the name that sorts first. The projection SHALL open no
port, SHALL branch on no platform's device-path convention, and SHALL add no port member to the
`device list` result.

#### Scenario: A board's port is projected

- **WHEN** a HAND control interface enumerates as `/dev/ttyACM1` with serial `05B8FFD649769855`
- **THEN** the projection answers `05B8FFD649769855 → /dev/ttyACM1`

#### Scenario: Repeated reports of one board collapse

- **WHEN** the host lists two ports for one `hw_id`, as `/dev/ttyACM1` and `/dev/ttyACM2`
- **THEN** the projection answers one entry, choosing the port name that sorts first so the answer does not depend on enumeration order

#### Scenario: The device list keeps its shape

- **WHEN** `hand device list --json` answers after this projection exists
- **THEN** each entry still carries exactly `dut`, `hw_id`, `online` and `configured`, and no port

### Requirement: Live board status

`hand device status [--device <DEVICE>] [--json]` SHALL report one live reading per
enumerated HAND board, each taken as one `ping` on the control session the daemon
holds for that board. `--device` SHALL select one board by enumerated `hw_id`. The
command SHALL sort the entries by `dut` then `hw_id` and derive its exit code from them.

#### Scenario: Status reaches the board through the daemon

- **WHEN** `hand device status` runs
- **THEN** it sends one `device.status` request, opening no control port itself, and starts a daemon when none answers

#### Scenario: A daemon that cannot be reached keeps its kind

- **WHEN** no daemon answers and none can be started
- **THEN** the command fails with the lifecycle kind that names why, such as `daemon-start-timeout` or `ipc-unavailable`, and stdout stays empty

#### Scenario: One reading per online board

- **WHEN** two HAND boards enumerate and the command runs without `--device`
- **THEN** its result holds both boards, each with one exchange performed against its own port

#### Scenario: One reading per online board

- **WHEN** the same two boards already have valid cached packages and another unfiltered status request runs
- **THEN** each board still receives a fresh ping rather than a cached status reading

#### Scenario: The DUT is selected

- **WHEN** the command runs with `--device` naming an enumerated `hw_id`
- **THEN** its result holds that one board, reported under its `model` or `hw_id`

#### Scenario: The named board is not connected

- **WHEN** `--device` names a board that does not enumerate
- **THEN** the command fails as `channel-not-found` and prints no result

#### Scenario: The selector matches nothing

- **WHEN** `--device` names no enumerated `hw_id`
- **THEN** the command fails as `channel-not-found` with a hint naming the 16-digit spelling, and prints no result

#### Scenario: Nothing is polled or cached

- **WHEN** the command runs twice with no change on the bench
- **THEN** each request performs its own `ping` on the session the daemon already holds, the report is not served from a stored reading, and nothing was polled in between

### Requirement: Live status entries

Every entry SHALL carry `dut`, `hw_id`, `online`, `configured` and `reachable`. When `reachable` is
true the entry SHALL also carry the board's `protocol`, `firmware`, `uptime` as an unsigned integer
count of milliseconds, and `mp_runtime` with its `heartbeat`; when it is false those four members
SHALL be absent and the entry SHALL carry an `error` string instead. `reachable` SHALL be true
exactly when a `ping` result arrived.

#### Scenario: A reachable board's entry

- **WHEN** a board answers `ping`
- **THEN** its entry carries `protocol` `0`, the board's `firmware`, its `hw_id`, its `uptime` and `mp_runtime.heartbeat`, and no `error`

#### Scenario: An unreachable board's entry

- **WHEN** an enumerated board's projected control port cannot be opened, or nothing answers within the budget
- **THEN** the entry carries `reachable` false and an `error` string, and omits `protocol`, `firmware`, `uptime` and `mp_runtime`

#### Scenario: An answering failure is not a reading

- **WHEN** the board answers `ping` with an error kind, such as firmware that does not implement it
- **THEN** the entry carries `reachable` false and an `error` naming that kind and message, because no result arrived

#### Scenario: A board with no port says so

- **WHEN** no control port enumerates for a board
- **THEN** that board contributes no status entry; an explicit selector naming it fails as
  `channel-not-found`, rather than producing a configured-but-offline ghost entry

#### Scenario: A silent board names its budget

- **WHEN** the port opens but nothing answers within the budget
- **THEN** its `error` names the 1000 ms budget

### Requirement: Live status output

With `--json` the command SHALL print one object whose `devices` array holds the entries sorted by
`dut` then `hw_id`. Its default mode SHALL print one table with `DUT`, `HW_ID`, `FIRMWARE`, `UPTIME`
and `HEARTBEAT`; an unreachable board's row SHALL carry `unreachable` in `FIRMWARE`, `-` in `UPTIME`
and `HEARTBEAT`, and one line on stderr SHALL name that board and its reason. stdout SHALL carry the
table alone.

#### Scenario: JSON is one sorted object

- **WHEN** the command runs with `--json`
- **THEN** stdout parses as one object whose `devices` array is sorted by `dut`, then `hw_id`, and carries nothing else

#### Scenario: The default table

- **WHEN** the command runs with a reachable board and without `--json`
- **THEN** stdout is a table headed `DUT`, `HW_ID`, `FIRMWARE`, `UPTIME`, `HEARTBEAT` carrying that board's live values

#### Scenario: An unreachable row is annotated

- **WHEN** a board cannot be read
- **THEN** its row carries `unreachable` in `FIRMWARE` and `-` in `UPTIME` and `HEARTBEAT`, and one stderr line names the board and the reason

### Requirement: Live status exit codes

Status SHALL exit `0` when at least one board enumerated and, if `--device` was supplied,
the selected board is reachable. It SHALL exit nonzero for an empty bench, an unreachable
selected board or a discovery/selection failure. Discovery/selection failures SHALL leave
stdout empty; unfiltered status SHALL report all enumerated boards even if some are unreachable.

#### Scenario: No board enumerates

- **WHEN** no board enumerates and no `--device` is given
- **THEN** the command exits nonzero and its JSON output is `{"devices":[]}`

#### Scenario: The named board does not answer

- **WHEN** `--device` names an enumerated board that does not answer
- **THEN** the command reports its unreachable entry and exits nonzero; an unenumerated selector instead fails as `channel-not-found` with no result

#### Scenario: An unnamed board is unreachable

- **WHEN** several boards enumerate and one cannot be read, without `--device`
- **THEN** the command reports every board, annotates the unreadable one and exits `0`

#### Scenario: Discovery fails

- **WHEN** USB enumeration fails
- **THEN** the command exits nonzero as `device-discovery-failed` and stdout stays empty

### Requirement: A board-side fault keeps its own kind

A missing control port, a failed open or exchange, a refused put or a read-back mismatch SHALL fail as
`device-provision-failed` carrying the daemon's message, naming the board and `/product/plugin.pkg`,
with stdout empty. A USB enumeration failure SHALL remain `device-discovery-failed`, and a failure to
reach or start the daemon SHALL keep the lifecycle kind that describes it.

#### Scenario: The board does not enumerate

- **WHEN** no control port projects for the given hardware ID
- **THEN** the command fails as `device-provision-failed`, names the hardware ID, and writes no file

#### Scenario: The board refuses the package

- **WHEN** the board answers the put with an error
- **THEN** the command fails as `device-provision-failed`, carries the board's message, and reports no success

#### Scenario: The read-back differs

- **WHEN** the bytes read back with `fs.get` differ from the built package
- **THEN** the command fails as `device-provision-failed`, names the path, and writes no file

#### Scenario: The daemon cannot be started

- **WHEN** `device status` or `device setup` cannot reach a daemon and cannot start one
- **THEN** the command fails with the lifecycle kind that names why, such as `daemon-start-timeout` or `ipc-unavailable`, and stdout stays empty

### Requirement: One control session per board

The daemon SHALL hold at most one control-link session per board `hw_id`, opened by the first request that needs that board and kept open while the board stays usable: not closed when the request ends, not closed while idle, and closed by no timeout. While a session is held the daemon owns that port, so another host process opening it fails. `hand daemon stop` SHALL close every session and free every port it held.

#### Scenario: The session outlives the command

- **WHEN** `hand device status` finishes and `hand device status` runs again for the same board
- **THEN** the second reading uses the session the daemon already holds, and no second open of that port happens

#### Scenario: Stopping frees the ports

- **WHEN** `hand daemon stop` runs while sessions are held
- **THEN** every session is closed, and the ports can be opened by another process afterwards

### Requirement: Requests for one board are serialized

Requests for one board SHALL be served one at a time in arrival order, including a `device.run`, which shares that board's session with its control-link work, and a request for one board SHALL NOT delay a request for a different board.

#### Scenario: Requests for one board queue

- **WHEN** two requests for the same board are issued while the first is running
- **THEN** the second waits for the first to finish, and neither interleaves with the other

#### Scenario: A run waits for a provision

- **WHEN** a `device.run` for a board is issued while that board's provision is between blocks
- **THEN** the run starts only after the provision's turn ends, and the board sees no REPL exchange during the write

#### Scenario: Another board does not wait

- **WHEN** a request for one board is running and a request for a different board arrives
- **THEN** the second board's request is served without waiting for the first

### Requirement: A lost board is dropped, not repaired

A session whose port disappears, whose request's open or exchange fails without a board answer, or
whose fresh enumeration answers a different port for the same `hw_id` SHALL be closed and forgotten.
That request SHALL fail with its existing kind; the next request for that board SHALL enumerate again
and open a new session. No exchange SHALL be retried or replayed inside a failed request. A warm-up
is not a request: its own control failure SHALL leave the session for the next request to judge.

#### Scenario: An unplug ends the session

- **WHEN** a board is unplugged while its session is held and a request for it is issued
- **THEN** the request reports the board as unreachable or fails as `device-provision-failed`, and the session is gone

#### Scenario: A replug is a new session

- **WHEN** a board comes back on a different port for the same `hw_id` and a request for it is issued
- **THEN** the daemon opens the newly enumerated port instead of reusing the old handle

#### Scenario: A failed write is not replayed

- **WHEN** an `fs.put` fails midway through a provision
- **THEN** the request fails, no block is re-sent, and re-running the command is the recovery

#### Scenario: A warm-up's control failure waits for a request

- **WHEN** a warm-up's control exchange fails and no request follows
- **THEN** nothing is reported, and the session is closed by the first request that observes the same failure

#### Scenario: An exchange without a board answer ends the session

- **WHEN** a request's open fails or its exchange ends without an answer from the board
- **THEN** the session is closed and forgotten, the request fails with its existing kind, and the next request for that board enumerates again and opens a new session

#### Scenario: A board-answered read error keeps the session

- **WHEN** a read's exchange is answered by the board with an error, such as `path-unknown`, `unsupported-method` or `malformed-frame`
- **THEN** the request fails with that answer's kind, the session stays open and held, and the next request for that board is served on it without a new open

### Requirement: The CLI sets no deadline of its own

`hand device status` and `hand device setup` SHALL NOT impose a deadline of their own on their
request, whether it is queued or running; the daemon SHALL bound each board exchange with the link's
per-exchange budget.

#### Scenario: A client clock does not decide

- **WHEN** a board is slow enough that a publish outlives any client-side budget
- **THEN** the command keeps waiting while each exchange stays within the link's budget, and it fails only on an exchange that does not

### Requirement: A disconnected client stops nothing it started

When a client disconnects, work it queued that has not started SHALL be abandoned without touching the
board, and a started `device.provision` SHALL run to completion - write, read-back, comparison - its
answer going to nobody. Nothing SHALL be retried automatically.

A command that exits before its answer SHALL NOT be treated as evidence of success or failure: the
outcome SHALL be confirmed by repeating the command, which writes the same bytes again and compares
the read-back.

#### Scenario: Queued work is abandoned

- **WHEN** a client sends a request for a board whose session is busy, then disconnects before the request starts
- **THEN** the request is dropped without touching the board

#### Scenario: A started provision finishes

- **WHEN** a client disconnects while its `device.provision` is between blocks
- **THEN** the daemon finishes the write, the read-back and the comparison, and no second write of the same package follows from the disconnect

#### Scenario: An exited command proves nothing

- **WHEN** a setup command exits while the daemon is still writing
- **THEN** neither success nor failure is reported to anyone, no binding is written, and re-running the command confirms the result by writing the same bytes and comparing the read-back

### Requirement: A daemon that predates the methods is reported

`hand device status` and `hand device setup` SHALL report a daemon that answers `unknown-method` as
`ipc-unavailable`, naming the method, with a hint that reaches a daemon able to serve it.

#### Scenario: An older daemon answers

- **WHEN** the running daemon does not implement `device.status` or `device.provision`
- **THEN** the command fails as `ipc-unavailable`, names the method the daemon does not implement, and hints at stopping the daemon so the next command starts this build's

### Requirement: An exchange that ends before both delimiters drops the REPL session state

A call's or a warm-up's REPL exchange that ends without both `\x04` delimiters, when the budget did not
expire first - no raw prompt within its bound, a malformed reply - SHALL drop only the REPL session
state and the digest it held, leaving the board's control handle and its session in place, so the next
call runs a fresh exchange and delivers the script again. A control link that fails mid-exchange is the
session's own loss and follows the lost-board rule instead of this one.

#### Scenario: A dead REPL is reopened

- **WHEN** a call fails because the raw prompt never arrived
- **THEN** the next call for that board runs a fresh exchange instead of reusing the dropped state

#### Scenario: A warm-up's lost exchange is reopened

- **WHEN** a warm-up's exchange ends without both delimiters
- **THEN** the next call for that board runs a fresh exchange instead of reusing the state the warm-up dropped

#### Scenario: A link failure ends the whole session

- **WHEN** the board's control link fails mid-exchange
- **THEN** the whole session is dropped and forgotten, and the next request for the board opens a new one

### Requirement: A warm-up is a turn of the board's session

A warm-up SHALL be one turn of the board's session, served in arrival order beside its pings,
publishes, reads and calls, so the board sees one exchange at a time. Its budget SHALL start at its own
first byte, so a call queued behind it keeps its full budget, and no turn SHALL reorder around it.

#### Scenario: A call behind a warm-up keeps its budget

- **WHEN** a call is queued while that board's warm-up runs
- **THEN** the call starts after it, and its 5 s budget starts at its own first byte

#### Scenario: One board, one exchange at a time

- **WHEN** a sweep warms a board while a publish for the same board is queued
- **THEN** both are served in arrival order on that board's session

### Requirement: The sweep forgets a board that stopped enumerating

The periodic sweep SHALL enumerate through the same enumeration a request performs, so a board absent
from it loses its session and its REPL session state at the next sweep, as a request that observed the
absence would. The next enumeration that reports that board SHALL open a new session and warm it
again.

#### Scenario: An unplugged board is forgotten between requests

- **WHEN** a board stops enumerating and no request asks for it
- **THEN** the next sweep drops its session and its REPL session state

#### Scenario: A board that returns is warmed in a new session

- **WHEN** the board enumerates again after that
- **THEN** a new session is opened, the script is delivered, and the first call reports `injected: false`

### Requirement: Host-side faults are distinguishable

An unreadable or invalid setup source document, or a script that cannot travel, SHALL fail
as `config-invalid` before any daemon is asked. Removed `--alias` SHALL be an argument-parser
error, not a host configuration lookup or alias-conflict check.

#### Scenario: The document is broken

- **WHEN** the `--from` document does not parse, or its script cannot travel
- **THEN** setup fails as `config-invalid` before any daemon request is sent

### Requirement: `device dump` reads the published package into a local directory

`hand device dump --to <DIR> [--device <DEVICE>] [--force] [--json]` SHALL read
`/product/plugin.pkg` from one board through the daemon's control session,
starting a daemon when none answers, and write the manifest bytes unchanged to
`<DIR>/plugin.json` and the script bytes unchanged to `<DIR>/<script>`, creating
`<DIR>` and the script's parent directories when absent. It SHALL open no port
itself and set no deadline of its own.

#### Scenario: `--to` is required

- **WHEN** the command runs without `--to`
- **THEN** the argument parser rejects the invocation before any work starts

#### Scenario: `--to` is empty or blank

- **WHEN** `--to` is given an empty value or one made only of ASCII whitespace
- **THEN** the argument parser rejects the invocation before any work starts, so no file is ever written into the working directory

#### Scenario: A package becomes two files

- **WHEN** the board's `/product/plugin.pkg` is the canonical package and `hand device dump --to out --json` runs
- **THEN** the command exits `0`, `out/plugin.json` holds the canonical document's bytes and `out/actions.py` the canonical script's bytes

#### Scenario: A nested script gets its directory

- **WHEN** the manifest declares `script` `bin/actions.py`
- **THEN** `out/bin/` is created and the script is written at `out/bin/actions.py`

#### Scenario: The board is only read

- **WHEN** the command runs
- **THEN** exactly one `device.read` for `/product/plugin.pkg` crosses the wire, no `device.provision` and no `device.run` is sent, and the stored bytes are unchanged

### Requirement: `device dump` checks `--to` before any daemon is asked

When `--to` names an existing path that is not a directory, the command SHALL fail
as `config-invalid` naming that path before any endpoint is resolved, any daemon is
started or any request is sent, and stdout SHALL stay empty.

#### Scenario: `--to` is a regular file

- **WHEN** `--to` names an existing regular file
- **THEN** the command exits non-zero, stderr carries `config-invalid` naming that file, and no request crosses the wire

### Requirement: A dump decides everything before it writes

After the read, the command SHALL validate the package in memory before creating
`<DIR>` or writing any file: the bytes as a version 1 package by the format rules
`product-plugin` states, the manifest by every document rule that needs no script
on disk, and the script section as UTF-8 text. A refusal SHALL fail as
`config-invalid` naming `/product/plugin.pkg` and the rule, create no directory,
write nothing and leave stdout empty.

#### Scenario: A document rule is refused

- **WHEN** the manifest breaks a rule that needs no script on disk, such as declaring `model` twice in one object, a malformed `model` or an unknown channel
- **THEN** the command fails as `config-invalid` naming the package and the broken rule, `<DIR>` is not created, and stdout is empty

#### Scenario: The script is not text

- **WHEN** the script section's bytes are not valid UTF-8
- **THEN** the command fails as `config-invalid` naming the package, and nothing is written

#### Scenario: A broken package is refused

- **WHEN** the stored bytes break any format rule `product-plugin` states
- **THEN** the command fails as `config-invalid` naming the package and the first rule that broke, and nothing is written

### Requirement: The script stays inside the dump directory

The manifest's `script` SHALL be a relative path whose every component is an
ordinary name, and its last component SHALL NOT be `plugin.json`, compared
without regard to ASCII case, so the script can never overwrite the dump's
manifest. Any other `script` SHALL fail as `config-invalid` naming the declared
value, write nothing and leave stdout empty. A shared script outside the
document's directory therefore cannot be exported; it stays legal to declare.

#### Scenario: A parent reference is refused

- **WHEN** the manifest declares `script` `../shared/actions.py`
- **THEN** the command fails as `config-invalid` naming `../shared/actions.py`, and `<DIR>` is not created

#### Scenario: The manifest's own name is refused

- **WHEN** the manifest declares `script` `Plugin.json`
- **THEN** the command fails as `config-invalid` naming that `script`, and nothing is written

#### Scenario: A nested path is accepted

- **WHEN** the manifest declares `script` `bin/actions.py`
- **THEN** the command succeeds and reports `script` as `<DIR>/bin/actions.py`

### Requirement: A dump does not overwrite without `--force`

Without `--force`, an existing `<DIR>/plugin.json` or an existing target script
SHALL fail the command as `config-invalid` naming that file and hinting at
`--force`, and SHALL leave every existing file unchanged. With `--force` both
files SHALL be replaced. The script SHALL be written first and `plugin.json` last,
each in one write with no temporary file; a write that fails SHALL be
`config-invalid` naming the path and the error.

#### Scenario: An existing manifest is kept

- **WHEN** `<DIR>/plugin.json` exists and `--force` is not given
- **THEN** the command fails as `config-invalid` naming that file with a `--force` hint, the file's bytes are unchanged, and no script is written

#### Scenario: `--force` replaces both files

- **WHEN** both files exist and `--force` is given
- **THEN** the command exits `0` and both files hold the package's bytes

#### Scenario: The manifest is written last

- **WHEN** the script is written and the manifest cannot be written
- **THEN** the command fails as `config-invalid` naming `<DIR>/plugin.json`, the complete script file stays, and no temporary file is left

### Requirement: The dump is byte-for-byte

The two files SHALL be the package's own section bytes: no member re-ordered,
re-formatted or re-encoded, and no newline added or removed. The package
`hand plugin check` builds from `<DIR>/plugin.json` SHALL equal the board's
`/product/plugin.pkg` byte for byte.

#### Scenario: The check reproduces the board's file

- **WHEN** the command succeeds on the canonical package and `hand plugin check <DIR>/plugin.json --json` runs
- **THEN** the check exits `0`, reports `total_bytes` equal to the dump's `size`, and the package it builds equals the board's bytes exactly

#### Scenario: An unformatted document survives

- **WHEN** the manifest carries indentation and a trailing newline, as the canonical one does
- **THEN** `<DIR>/plugin.json` holds those exact bytes rather than a re-rendered document

### Requirement: Dump output

With `--json`, the command SHALL print one object with exactly the string members
`hw_id`, `path`, `directory`, `document` and `script` and the integer member
`size`, in that order: the board the daemon resolved, `/product/plugin.pkg`, the
absolute `--to`, `<DIR>/plugin.json`, the absolute script path and the package's
byte length. The default mode SHALL print the same six facts as indented text.
Nothing SHALL be printed before both files are written.

#### Scenario: JSON output

- **WHEN** `hand device dump --to out --device 05B8FFD649769855 --json` succeeds on the canonical package
- **THEN** stdout is one object `{"hw_id": "05B8FFD649769855", "path": "/product/plugin.pkg", "directory": "<out>", "document": "<out>/plugin.json", "script": "<out>/actions.py", "size": 239}` with every path absolute, and nothing else

#### Scenario: Default output

- **WHEN** the same dump runs without `--json`
- **THEN** stdout carries the same six values as indented `name: value` lines, not JSON

#### Scenario: A failure prints nothing

- **WHEN** any step fails
- **THEN** stdout stays empty and the object is never partially printed

### Requirement: A dump selects its board by alias, hw_id or the only board

`--device` SHALL be forwarded as typed, rejected only when empty, and resolved by the daemon
against enumerated `hw_id`s only, or the only board when absent. A model is not a selector.
Unmatched selection SHALL be `channel-not-found`; several boards without a selector SHALL
be `channel-attribution-ambiguous` naming every candidate `hw_id`. Neither failure SHALL
perform a dump read or write.

#### Scenario: An alias selects its board

- **WHEN** `hand device dump --to out --device front-lock` names a published model rather than an enumerated `hw_id`
- **THEN** it fails as `channel-not-found`, reads no package and writes nothing

#### Scenario: The only board answers without a selector

- **WHEN** exactly one control port enumerates and `hand device dump --to out` runs without `--device`
- **THEN** the package is read from that board and `hw_id` names it

#### Scenario: A selector that names nothing is refused

- **WHEN** `--device` names no enumerated `hw_id`
- **THEN** the command fails as `channel-not-found` naming the spelling, nothing is written and stdout is empty

### Requirement: Dump failures keep their meaning

A failure SHALL exit non-zero, print nothing on stdout, and keep the kind the
daemon decided or `config-invalid` for a host-side refusal; no kind is added. A
board that stores no `/product/plugin.pkg` SHALL be `config-invalid` naming the
path and hinting `hand device setup --from <FILE> --device <hw_id>` as the command
that publishes it. A board that cannot be read SHALL be `channel-offline`.

#### Scenario: Nothing is published

- **WHEN** the board stores no `/product/plugin.pkg` and answers `path-unknown`
- **THEN** the command fails as `config-invalid`, names that path, hints `hand device setup --from <FILE> --device <hw_id>`, creates no directory, prints nothing on stdout, and exits non-zero

#### Scenario: The board cannot be read

- **WHEN** the selected board's control port cannot be opened or the exchange fails without a board answer
- **THEN** the command fails as `channel-offline` naming the board, and nothing is written

### Requirement: A board's identity is its package

A DUT SHALL be identified by the board's `hw_id`, which is the USB serial number the
board enumerates with, and named by the `model` of the package it publishes at
`/product/plugin.pkg`. No host binding file SHALL declare, name or bind a board. A board
that publishes no valid package SHALL NOT execute `call` or `download` or be granted a
channel lease; the request SHALL fail as `config-invalid` hinting `hand device setup`.

#### Scenario: A published board is configured from any directory

- **WHEN** a board publishes a package whose `model` is `stm32h743` and `hand device list`
  runs from a working directory holding no `.hand/`
- **THEN** the entry carries `dut` `stm32h743`, `hw_id`, `online` `true` and `configured` `true`

#### Scenario: An unpublished board is implicit

- **WHEN** a board enumerates and publishes no package
- **THEN** the entry carries `dut` equal to its `hw_id` and `configured` `false`

#### Scenario: No host file is consulted

- **WHEN** a file under `%APPDATA%\hand\devices\` or `~/.config/hand/devices/` declares an
  alias for the attached board
- **THEN** that file is not read, and the board is listed exactly as it would be without it

#### Scenario: A no-UART package still identifies the board

- **WHEN** the cached package validates with a download target omitting channel
- **THEN** the board is configured and named by its model without a CH344 or target UART prerequisite

### Requirement: The package is read once per session

The daemon SHALL read a board's `/product/plugin.pkg` once per control session, at the first
enumeration reporting its control port, and keep the bytes and their validation result in memory for
that session. A successful read or a `path-unknown` answer judges the session: cache fill and sweeps
SHALL issue no further package `fs.get` on it. Other board-answered errors do not judge it, so fill
MAY read again on a later sweep. Cache fill SHALL need nothing beyond the control port and no
warm-up.

#### Scenario: The first enumeration reads the package

- **WHEN** a board enumerates for the first time in a daemon session
- **THEN** one `fs.get` of `/product/plugin.pkg` is performed on its control session and no
  document-dependent request performs its own read; explicit `device.read` remains an exception

#### Scenario: A control-only board is cached

- **WHEN** a board enumerates its control port
- **THEN** its package is still read and cached once, list derives `dut` and `configured` from
  it, and the cache fill runs independently of any script warm-up

#### Scenario: A replugged board is read again

- **WHEN** a board stops enumerating and later enumerates again in the same daemon session
- **THEN** the package is read once more at the new session's first enumeration

#### Scenario: A board that publishes no package is read once

- **WHEN** a board answers a session's package read with `path-unknown`
- **THEN** that session performs no further package read for cache fill or a sweep, no cached package exists for that board, and the session stays open

#### Scenario: Another board error does not judge the session

- **WHEN** a session's package read is answered by the board with an error other than `path-unknown`
- **THEN** the session stays open and unjudged, a later sweep MAY perform another package `fs.get` on it, and a later successful or `path-unknown` answer judges it

#### Scenario: A board that publishes no package stays unconfigured

- **WHEN** `hand device list`, `hand call` and `hand download` follow a session's `path-unknown` answer
- **THEN** the entry carries `configured` `false`, the two requests fail as `config-invalid` hinting `hand device setup`, and none of the three performs a package read

#### Scenario: A publish on a judged session refreshes the cache

- **WHEN** a `device.provision` publishes a package whose read-back agreed on a session that already answered `path-unknown`
- **THEN** the cache holds the compared bytes, the session performs no further package read for cache fill or a sweep, and no `fs.get` beyond the publish's own read-back is issued

#### Scenario: A new session reads the package again

- **WHEN** a board whose session answered `path-unknown` loses that session and a new control session is opened for it
- **THEN** the new session performs its own package read at its first enumeration

#### Scenario: An explicit read still reads a judged board

- **WHEN** `hand plugin info` or `hand device dump` runs on a board whose session already answered `path-unknown`
- **THEN** the package path is read over that control session on the request, the board's `path-unknown` answer is reported as it is, and the session stays open

### Requirement: A publish refreshes the cached package

A `device.provision` whose read-back agreed SHALL replace the cached package with the
compared bytes without a read.

#### Scenario: A publish refreshes the cache

- **WHEN** `hand device setup` publishes bytes the daemon compared equal
- **THEN** the cache holds those bytes and no second `fs.get` is performed

### Requirement: A broken package is cached as broken

A package that fails validation SHALL be cached together with the reason, and requests
SHALL NOT re-read it. A request that needs the document SHALL fail as `config-invalid`
naming `/product/plugin.pkg`, the reason and hinting `hand device setup`.

#### Scenario: A broken package is not re-read

- **WHEN** the cached package failed validation and `hand call`, `hand download` and `hand device list`
  follow
- **THEN** each is answered from the cache, none performs a control read, and the first two fail
  as `config-invalid` hinting `hand device setup`

### Requirement: `plugin info` and `device dump` read the board

A `device.read` of the package path SHALL always read the board, and SHALL refresh the
cached package with the bytes it read when the read succeeds.

#### Scenario: `plugin info` and `device dump` read the board

- **WHEN** `hand plugin info` or `hand device dump` names a board
- **THEN** the package bytes are read over the control session on that request, not served from
  the cache

### Requirement: The product document is resolved by `model`

For every request that needs a product document - `call`, `download` and a channel lease -
the daemon SHALL resolve the document by one rule, against the working
directory the requesting command carried. When that directory holds `.hand/plugin.json` that
loads under the document rules and whose `model` equals the cached package's `model`, that
document and the script it names are used and reported with `source` `local`.

#### Scenario: A matching local document is the newest

- **WHEN** the requesting command's working directory holds `.hand/plugin.json` with `model` `stm32h743`, the
  board's package carries the same `model`, and the local script differs from the package's
- **THEN** `hand call` delivers the local script and reports `source` `local` and the local
  document's path

#### Scenario: A local document for an unpublished board

- **WHEN** the requesting command's working directory holds `.hand/plugin.json` with `model` `stm32h743` and the
  attached board publishes no package
- **THEN** `hand call` and `hand download` fail as `config-invalid` hinting `hand device setup`

### Requirement: No local document uses the board's package

When the requesting command's working directory holds no `.hand/plugin.json`, the cached package's
manifest section and script section SHALL be used and reported with `source` `board`.

#### Scenario: No local document uses the board

- **WHEN** the requesting command's working directory holds no `.hand/plugin.json` and the board publishes
  a valid package
- **THEN** `hand call` delivers the package's script section and reports `source` `board` with
  `/product/plugin.pkg` as both document and script

### Requirement: A differing or broken local document is refused

When `.hand/plugin.json` exists under the requesting command's working directory and its `model`
differs from the cached package's, or the document fails a document rule, the request SHALL fail
as `config-invalid` naming the local document and, for a differing `model`, both models.

#### Scenario: A different model is refused

- **WHEN** the requesting command's working directory holds `.hand/plugin.json` with `model` `rearlock-bl618`
  and the attached board's package carries `model` `stm32h743`
- **THEN** `hand call` and `hand download` fail as `config-invalid` naming the local document,
  `stm32h743` and `rearlock-bl618`, and nothing runs

#### Scenario: A broken local document is not replaced by the board copy

- **WHEN** the requesting command's working directory holds `.hand/plugin.json` that exists but fails a
  document rule, and the board publishes a valid package
- **THEN** the request fails as `config-invalid` naming that document, and nothing runs

#### Scenario: Two directories resolve differently on one daemon

- **WHEN** two directories each hold a `.hand/plugin.json` with the board's `model` and different
  scripts, and `hand call` runs once from each against the same daemon
- **THEN** each call delivers its own directory's script, reports `source` `local` with its own
  path, and the second reports `injected` `true`

### Requirement: The warm-up delivers the board's script

The daemon SHALL warm a board unprompted, once per session for this trigger, at the first
enumeration that reports its control port, with the cached package's
script section. The warm-up SHALL consult no working directory, because no request triggered
it. A request that resolves a local document SHALL deliver that document's script when its
bytes differ from the session's held digest, exactly as the delivery rule already prescribes.

#### Scenario: A matching local document is warmed

- **WHEN** a board enumerates, and a `hand call` from a directory holding a matching `.hand/plugin.json`
  follows
- **THEN** the warm-up delivered the package's script, the call delivers the local script because its
  bytes differ, and the call reports `injected` `true` and `source` `local`

#### Scenario: A mismatching model warms nothing extra

- **WHEN** a board is warmed from its package and a `hand call` from a directory whose `.hand/plugin.json`
  declares a `model` the package does not follows
- **THEN** the call fails as `config-invalid` naming both models, and the warm-up's delivery stands

### Requirement: Selection is by `hw_id` or the only board

Single-board operations SHALL select an enumerated `hw_id` via `--device`, or the only
board when omitted. No match SHALL be `channel-not-found`; several boards without a
selector SHALL be `channel-attribution-ambiguous` naming every `hw_id`. `model` and `--dut`
SHALL NOT be selectors. Unfiltered list/status SHALL report all enumerated boards.

#### Scenario: The only board answers without a selector

- **WHEN** one board enumerates and `hand call step` runs with no `--device`
- **THEN** the call runs on that board and reports its `hw_id`

#### Scenario: Two boards need a selector

- **WHEN** two boards enumerate and `hand download` runs with no `--device`
- **THEN** it fails as `channel-attribution-ambiguous` naming both `hw_id`s and hinting `--device`

#### Scenario: A model is not a selector

- **WHEN** `hand call step --device stm32h743` runs
- **THEN** it fails as `channel-not-found` naming the spelling and hinting the 16-digit form

#### Scenario: A board that is not attached

- **WHEN** `--device` names a board that does not enumerate
- **THEN** the command fails as `channel-not-found` naming the spelling, and no port is opened

#### Scenario: Channel commands take `--device`

- **WHEN** `hand channel read serial:0 --dut front-lock` runs
- **THEN** the argument parser rejects `--dut` with exit status `2`, and `--device` is accepted
  as the selector

### Requirement: `device setup` publishes and writes nothing locally

`hand device setup [--from <FILE>] --device <HW_ID> [--json]` SHALL settle the host rules -
the hardware ID's shape, the document at `--from` through the plugin loader, the package
built from it - and then publish that package at `/product/plugin.pkg`, read it back and
compare. It SHALL write no local file. `--from` SHALL default to `.hand/plugin.json` under
the working directory. It SHALL NOT accept `--alias`. The answer SHALL carry `dut` (the
document's `model`), `hw_id`, `path` and `size`.

#### Scenario: Setup from the default document

- **WHEN** `hand device setup --device 08DBBFF88E249747` runs in a directory holding a valid
  `.hand/plugin.json`
- **THEN** that document's package is published, and the answer's `dut` is its `model`

#### Scenario: No local write

- **WHEN** setup publishes and compares successfully
- **THEN** no file outside the working directory is created or changed

#### Scenario: An explicit alias is refused

- **WHEN** `--alias` is given
- **THEN** the argument parser rejects the invocation with exit status `2`

#### Scenario: Republishing is unconditional

- **WHEN** setup runs twice with the same document and board
- **THEN** the same bytes are published and confirmed both times, and both runs exit `0`

#### Scenario: Setup publishes a SWD target without a UART

- **WHEN** the valid source document declares a SWD target with no channel
- **THEN** setup publishes and compares its package without UART borrowing, adding no binding or hardware ID to its manifest

### Requirement: Channel settings come from the document

Channel settings SHALL merge document entries over defaults: 115200 baud, 8 data bits,
no parity, one stop bit, no flow control, LF and a 4 MiB ring. Binding SHALL use the cached
manifest; a lease SHALL use the request-resolved document. No per-DUT host binding or
override file SHALL contribute values, and no command SHALL write one.

#### Scenario: A product default applies

- **WHEN** the cached manifest declares 921600 baud for `serial:0`
- **THEN** that channel opens at 921600 with the other fields at their built-in defaults

#### Scenario: A local document's baud rate is lent

- **WHEN** the requesting command's `.hand/plugin.json` matches the board's package by `model` and declares a
  `baud_rate` the cached manifest does not
- **THEN** the lease lends the channel at the local document's rate

### Requirement: `channel ls` reads no document

`hand channel ls` SHALL report each bound channel's state from the daemon's own binding and
SHALL read neither the board's package nor the local document. It SHALL list the channels of
the selected board, or of the bench's only board without `--device`.

#### Scenario: A broken package does not change the list

- **WHEN** the selected board's cached package failed validation
- **THEN** `channel ls` answers the board's declared channels with their state and no warning

### Requirement: One REPL session per control session

The daemon SHALL hold at most one REPL session per board `hw_id` with that board's control session: at
most one raw-REPL exchange over the board's `repl:0` stream at a time, begun by the first call or
warm-up that needs the board, with no second serial port opened for the REPL. It lives while the
board's control session lives, and a raised script, a warm-up whose delivery raised, and an expired
budget keep it. The digest of the script last delivered is dropped when the REPL session ends.

#### Scenario: Two runs reuse the REPL session

- **WHEN** `hand call step` finishes for a board and `hand call step` runs again for the same board
- **THEN** the second call runs in the session the first used, over the already-open `repl:0` stream, and no second open of any port happens

#### Scenario: A raised script keeps the session

- **WHEN** a call fails because the function raised, and a `device status` then asks for the same board
- **THEN** the status is answered from the control handle that was never dropped, and the REPL session and its digest are still held

#### Scenario: Stopping ends the REPL session

- **WHEN** `hand daemon stop` runs while a REPL session is held
- **THEN** the session is closed and another process can open the board's control port

#### Scenario: A warmed board keeps its session

- **WHEN** a warm-up delivered the script and a call follows for that board
- **THEN** the call runs in the session the warm-up used, and no second open of any port happens
