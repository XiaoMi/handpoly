## MODIFIED Requirements

### Requirement: `device setup` installs one binding

`hand device setup --from <FILE> --device <HW_ID> [--json]` SHALL settle every host-side rule before
it touches a board: the hardware ID, the template at `--from`, the product plugin it references, the
package built from that plugin, an alias another hardware ID claims, and the document it would
install. It SHALL then publish that package at `/product/plugin.pkg` through the daemon's control
session for the board as one request, completed by the daemon as a write, a read-back and a
comparison of the bytes inside one turn, and only when the daemon answers that they agree write
`${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/<HW_ID>.json`, creating that directory when it is
absent. `--device` SHALL be exactly 16 uppercase hexadecimal digits, and both arguments SHALL be
required. A daemon SHALL be started lazily when none answers, and the command SHALL open no port
itself. The installed document SHALL hold the template's members and `hw_id` only: no package path,
size or timestamp SHALL be recorded in it.

#### Scenario: Template is installed

- **WHEN** a valid template and a 16-digit hardware ID are given, the configuration directory holds no conflicting alias, and that board has a control port
- **THEN** the package is published at `/product/plugin.pkg` and read back identical, `<HW_ID>.json` is created, the command exits `0`, and it reports the alias, the hardware ID, the written path, the published path and the size

#### Scenario: Hardware ID is malformed

- **WHEN** `--device` is short, lowercase, or not hexadecimal
- **THEN** the argument parser rejects the invocation before any file is read

#### Scenario: Board is unplugged and no daemon runs

- **WHEN** the board is absent, or no daemon is running and none can be started, and a valid template and hardware ID are given
- **THEN** the command fails as `device-provision-failed` or with the lifecycle kind that names the daemon fault, nothing is published, and no file is written

#### Scenario: Running twice writes the same document

- **WHEN** setup runs again with the same template and hardware ID
- **THEN** the same bytes are published and confirmed again, the file's bytes after the second run equal its bytes after the first, and the command exits `0`

### Requirement: A failed setup writes nothing

A setup that fails at any step SHALL leave the set of files in the configuration directory unchanged,
and a failure before the publish SHALL also leave the board's `/product/plugin.pkg` unchanged. No
directory SHALL be created and no temporary file SHALL be written before the publish answers. The
target path SHALL never hold a partial document, and a process killed while writing SHALL leave at
most one temporary file beside it, whose name SHALL NOT end in `.json` so the loaders never parse it,
and which a run that reaches the write replaces. A confirmed publish whose local write then fails
SHALL report `config-invalid` naming the target path, hinting that the package is already published
and that re-running writes the binding; the board SHALL NOT be rolled back.

#### Scenario: Plugin does not resolve

- **WHEN** the template's `plugin` path does not exist and the configuration directory does not exist either
- **THEN** setup fails before any daemon request, the directory is not created, and the board's package is untouched

#### Scenario: Interrupted before completion

- **WHEN** the process is killed while installing onto a hardware ID that had no file
- **THEN** no file exists at that path, and at most one temporary file whose name does not end in `.json` is left in the directory

#### Scenario: The board refuses the package

- **WHEN** the board answers the put with an error
- **THEN** the command fails as `device-provision-failed` and the configuration directory keeps exactly the files it had

#### Scenario: The host write fails after the board confirmed

- **WHEN** the bytes were published and read back identical and the configuration file then cannot be written
- **THEN** the command fails as `config-invalid` naming that path, hints that the package is already published and that a re-run writes the binding, and leaves the board publishing the new package

### Requirement: Conflicts are refused, never resolved

Setup SHALL fail as `config-invalid`, naming both files, when the template's alias is already claimed
by another hardware ID, because an alias is a name a person assigned to a board. That precheck SHALL
run before the board is touched, so a refused conflict publishes nothing. Setup SHALL replace a file
that declares the same hardware ID without treating it as a conflict, and SHALL skip a sibling that
does not parse while prechecking.

#### Scenario: Alias belongs to another board

- **WHEN** another file already claims `lock-1` under a different `hw_id`
- **THEN** setup fails, names both files, hints that the other file is removed when this board replaces it, and publishes nothing

#### Scenario: Same board, new template

- **WHEN** the hardware ID's own file exists with the same alias and that board has a control port
- **THEN** setup publishes the package, replaces that file, and exits `0`

#### Scenario: Broken sibling does not block

- **WHEN** another file in the directory is unparsable and the board has a control port
- **THEN** setup skips it, publishes the package, installs the binding, and exits `0`

### Requirement: Setup output

With `--json`, setup SHALL print one object with exactly the string members `dut`, `hw_id`, `file` and
`path` and the integer member `size`, in that order. Its default mode SHALL print those five values as
indented text. `dut` SHALL be the template's alias, `hw_id` the requested hardware ID, `file` the
written path, and `path` and `size` the daemon's confirmed answer. Nothing SHALL be printed before
every step succeeded.

#### Scenario: JSON output

- **WHEN** `hand device setup --from devices/lock-1.json --device 05B8FFD649769855 --json` succeeds
- **THEN** stdout is one object `{"dut": "...", "hw_id": "...", "file": "...", "path": "/product/plugin.pkg", "size": 239}` and nothing else

#### Scenario: Default output

- **WHEN** the same install runs without `--json`
- **THEN** stdout carries the same five values as readable text, not JSON

#### Scenario: A failure prints nothing

- **WHEN** any step fails
- **THEN** stdout stays empty and the object is never partially printed

### Requirement: Provisioning failures are distinguishable

A host-side fault SHALL fail as `config-invalid` before any daemon is asked: an unreadable or invalid
template, a missing or invalid plugin, a script that cannot travel, an alias conflict, or a rendered
document that breaks a loader rule. A missing control port, a failed open or exchange, a refused put
or a read-back mismatch SHALL fail as `device-provision-failed` carrying the daemon's message, naming
the board and `/product/plugin.pkg`, with stdout empty. A USB enumeration failure SHALL remain
`device-discovery-failed`, and a failure to reach or start the daemon SHALL keep the lifecycle kind
that describes it.

#### Scenario: The board does not enumerate

- **WHEN** no control port projects for the given hardware ID
- **THEN** the command fails as `device-provision-failed`, names the hardware ID, and writes no file

#### Scenario: The board refuses the package

- **WHEN** the board answers the put with an error
- **THEN** the command fails as `device-provision-failed`, carries the board's message, and reports no success

#### Scenario: The read-back differs

- **WHEN** the bytes read back with `fs.get` differ from the built package
- **THEN** the command fails as `device-provision-failed`, names the path, and writes no file

#### Scenario: The template is broken

- **WHEN** the template does not parse or its plugin does not resolve
- **THEN** the command fails as `config-invalid` before any daemon request is sent

#### Scenario: The daemon cannot be started

- **WHEN** `device status` or `device setup` cannot reach a daemon and cannot start one
- **THEN** the command fails with the lifecycle kind that names why, such as `daemon-start-timeout` or `ipc-unavailable`, and stdout stays empty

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

## REMOVED Requirements

### Requirement: `device provision` uploads a plugin package

**Reason**: Publishing is no longer a command of its own; `device setup` publishes as part of the one
act that also records the binding, in the order that cannot leave a bench half-installed.

**Migration**: Replace `hand device provision --from <FILE> --device <HW_ID>` with `hand device setup
--from <FILE> --device <HW_ID>`. It takes the same template, publishes the same package to
`/product/plugin.pkg` with the same read-back, and additionally writes `<HW_ID>.json`.

### Requirement: `device provision` reports what the daemon confirmed

**Reason**: The report now also carries the file setup wrote, so it is `device setup`'s output and
`Setup output` states it once.

**Migration**: Read `dut`, `hw_id`, `path` and `size` from `hand device setup --json`; the merged
object adds `file` and changes nothing else.
