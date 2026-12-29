# CLI Conventions Specification

## Purpose
Fixes the output, error and exit contract every `hand` command obeys, so humans, scripts and agents read the same behaviour from any capability the CLI grows.

## Requirements

### Requirement: One object, readable by default, JSON on request

A command that reports a single result object SHALL print human-readable text, or a table, by default and, with `--json`, exactly one JSON object on stdout whose field names stay stable as messages are reworded. Stream and list commands follow their own framing rules instead.

#### Scenario: JSON output is one object

- **WHEN** a command reporting one result object runs with `--json`
- **THEN** its stdout parses as a single JSON object and nothing else

#### Scenario: Default output is readable

- **WHEN** the same command runs without `--json`
- **THEN** its stdout is human-readable text or a table, not JSON

### Requirement: Exit status reports success

A command SHALL exit `0` on success and non-zero on any failure, so scripts can branch on status
alone. A command that takes a live reading SHALL exit non-zero when the reading it was asked for did
not happen — the board its `--dut` selector named gave no answer, or it found no board to read —
although it reports what it observed, because its status answers for the reading and not for the
invocation.

#### Scenario: Success

- **WHEN** a command completes its work and reports the positive outcome or the negative fact it was asked for
- **THEN** it exits `0`

#### Scenario: Failure

- **WHEN** a command cannot complete its work
- **THEN** it exits non-zero

#### Scenario: A reading did not happen

- **WHEN** a command is asked through `--dut` for one board's live reading and gets none, or is asked for any board's and finds none to read
- **THEN** it exits non-zero, so a script branching on the status alone sees that the reading it was asked for was not taken

### Requirement: Errors are structured and go to stderr

A command that fails once its arguments parse SHALL write one structured JSON error object to stderr,
in both output modes, carrying `kind`, `message` and, when a next step is known, `hint`; stdout SHALL
stay empty on failure. An invocation rejected before that point reports through the argument parser's
own diagnostics. A discovery failure, and a selector that matches nothing, are failures in this
sense.

#### Scenario: Failure in JSON mode

- **WHEN** a command fails once its arguments parse, with `--json`
- **THEN** stderr parses as a JSON object with `kind` and `message`, and stdout is empty

#### Scenario: Failure in human mode

- **WHEN** a command fails once its arguments parse, without `--json`
- **THEN** stderr still carries the structured JSON error object, so scripts parse errors the same way in both modes

#### Scenario: Discovery itself fails

- **WHEN** the identity configuration or USB enumeration cannot be read
- **THEN** stdout is empty and stderr carries the structured error object with its `kind`

### Requirement: stdout carries payload only

Diagnostics, progress and warnings SHALL go to stderr, so stdout of any command can be piped or parsed without filtering.

#### Scenario: Streaming into a consumer

- **WHEN** a command's stdout is piped into another program while it emits warnings
- **THEN** the consumer receives only the payload, and the warnings appear on stderr

### Requirement: Reporting an absence is not a failure

A query that successfully reports a negative fact SHALL exit `0`; only a query that cannot be
answered SHALL exit non-zero. A command that reports the outcome of a live exchange with hardware
SHALL exit non-zero both when the `--dut` selector named a board that gave no answer and when the
command found no board to measure at all, even though its payload carries what it observed: what
failed is the reading it was asked for, not the question it answered.

#### Scenario: Asking whether a daemon is running

- **WHEN** a query reports that the thing asked about is not present, such as no running daemon
- **THEN** it exits `0` and its payload carries the negative answer, because the question was answered

#### Scenario: The selector named a board that gave no answer

- **WHEN** a command is asked through `--dut` for one board's live reading and that board does not answer
- **THEN** it reports that board's state and exits non-zero, because the reading it was asked for did not happen

#### Scenario: A live reading found nothing to measure

- **WHEN** a command that takes a live reading finds no board to read
- **THEN** it exits non-zero and its payload reports that nothing was found, because no reading was taken

### Requirement: A live reading is not an invocation failure

A command that exits non-zero because a `--dut`-named board gave no answer, or because it found no
board to read, SHALL NOT be read as a failed invocation: its report stays on stdout, one stderr line
names each board that could not be read, and no structured error object is emitted.

#### Scenario: A named board gave no answer

- **WHEN** a command exits non-zero because the board its `--dut` selector named did not answer
- **THEN** its report stays on stdout, stderr carries one line naming that board and the reason, and no structured error object is written

#### Scenario: No board was found to read

- **WHEN** a command that takes a live reading finds no board to read
- **THEN** its report stays on stdout, stderr carries no structured error object, and the non-zero status alone says the reading did not happen

### Requirement: Argument errors are distinguishable from execution errors

A command line the CLI cannot parse SHALL exit non-zero before any work starts, and the CLI SHALL make clear it rejected the invocation rather than failed while running.

#### Scenario: Unknown subcommand

- **WHEN** a command is invoked with a subcommand that does not exist
- **THEN** it exits non-zero without contacting the daemon

### Requirement: The version line names the build

`hand --version` SHALL print exactly one line on stdout, `hand <version> (<commit>)`,
where `<version>` is the package version the root `Cargo.toml` declares and `<commit>`
is the abbreviated hash of the `HEAD` the binary was built from. A build whose source
tree held no git checkout SHALL print `hand <version>` with no parenthesised part,
because there is no commit to name and a placeholder would claim one. The line SHALL
be the same for every build of the same commit.

#### Scenario: Built from a git checkout

- **WHEN** `hand --version` runs from a binary built in a tree whose `HEAD` is commit `<sha>`
- **THEN** stdout is `hand <version> (<short>)`, where `<short>` is the abbreviated `<sha>` git prints for that tree, and nothing else is printed

#### Scenario: Built without a git checkout

- **WHEN** `hand --version` runs from a binary built from a tree with no `.git`
- **THEN** stdout is `hand <version>` with no parenthesis, and nothing else is printed

#### Scenario: Two builds of one commit

- **WHEN** the same commit is built twice
- **THEN** both binaries print the same `--version` line

#### Scenario: The help shows the same version

- **WHEN** `hand --help` runs
- **THEN** the version it shows matches the line `hand --version` prints

### Requirement: A channel locator names a channel, not a device

A channel locator a command reports or accepts SHALL name a logical channel of the board
it operates on, and SHALL NOT name the USB device that carries it. Its spelling SHALL be the
one `control-link` defines, so a command accepts every well-formed locator and refuses a
value that is not a locator.

#### Scenario: The command reports the locator, not the device

- **WHEN** a command reports a channel that a bridge interface carries
- **THEN** it reports that channel's locator and names no device model

#### Scenario: A locator the board does not have

- **WHEN** a command names `serial:4` on a board whose channels are `serial:0` through `serial:3` and `swd:0`
- **THEN** the command fails as `channel-not-found` and names the channels the board has

#### Scenario: A value that is not a locator

- **WHEN** a command names `serial:00`
- **THEN** the command fails as `channel-not-found` and addresses no channel

### Requirement: A locator names a channel of the board that carries it

One locator name MAY be carried by different devices on different boards. A command that
names a locator the bound board does not declare SHALL fail as `channel-not-found` and name
the channels the board declares.

#### Scenario: The same name on two boards

- **WHEN** one board carries its channel `serial:0` on a bridge device and another board carries `serial:0` on its own interface
- **THEN** both boards report the locator `serial:0` and neither report names the device

#### Scenario: A locator the board lacks

- **WHEN** a command names `serial:0` on a board whose channels are `swd:0` alone
- **THEN** the command fails as `channel-not-found` and names the channels the board has

#### Scenario: A locator beyond today's five

- **WHEN** a board declares the channel `serial:4` and a command names it
- **THEN** the command addresses that channel and reports the locator `serial:4`
