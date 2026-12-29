# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
