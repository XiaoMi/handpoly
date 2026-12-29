# Spec Delta

## Purpose

Fixes the output, error and exit contract every `hand` command obeys, so humans, scripts and agents read the same behaviour from any capability the CLI grows.

## ADDED Requirements

### Requirement: One object, readable by default, JSON on request

A command that reports a single result object SHALL print human-readable text, or a table, by default and, with `--json`, exactly one JSON object on stdout whose field names stay stable as messages are reworded. Stream and list commands follow their own framing rules instead.

#### Scenario: JSON output is one object

- **WHEN** a command reporting one result object runs with `--json`
- **THEN** its stdout parses as a single JSON object and nothing else

#### Scenario: Default output is readable

- **WHEN** the same command runs without `--json`
- **THEN** its stdout is human-readable text or a table, not JSON

### Requirement: Exit status reports success

A command SHALL exit `0` on success and non-zero on any failure, so scripts can branch on status alone.

#### Scenario: Success

- **WHEN** a command completes its work
- **THEN** it exits `0`

#### Scenario: Failure

- **WHEN** a command cannot complete its work
- **THEN** it exits non-zero

### Requirement: Errors are structured and go to stderr

A command that fails once its arguments parse SHALL write one structured JSON error object to stderr, in both output modes, carrying `kind`, `message` and, when a next step is known, `hint`; stdout SHALL stay empty on failure. An invocation rejected before that point reports through the argument parser's own diagnostics.

#### Scenario: Failure in JSON mode

- **WHEN** a command fails once its arguments parse, with `--json`
- **THEN** stderr parses as a JSON object with `kind` and `message`, and stdout is empty

#### Scenario: Failure in human mode

- **WHEN** a command fails once its arguments parse, without `--json`
- **THEN** stderr still carries the structured JSON error object, so scripts parse errors the same way in both modes

### Requirement: stdout carries payload only

Diagnostics, progress and warnings SHALL go to stderr, so stdout of any command can be piped or parsed without filtering.

#### Scenario: Streaming into a consumer

- **WHEN** a command's stdout is piped into another program while it emits warnings
- **THEN** the consumer receives only the payload, and the warnings appear on stderr

### Requirement: Reporting an absence is not a failure

A query that successfully reports a negative fact SHALL exit `0`; only a query that cannot be answered SHALL exit non-zero.

#### Scenario: Asking whether a daemon is running

- **WHEN** a query reports that the thing asked about is not present, such as no running daemon
- **THEN** it exits `0` and its payload carries the negative answer, because the question was answered

### Requirement: Argument errors are distinguishable from execution errors

A command line the CLI cannot parse SHALL exit non-zero before any work starts, and the CLI SHALL make clear it rejected the invocation rather than failed while running.

#### Scenario: Unknown subcommand

- **WHEN** a command is invoked with a subcommand that does not exist
- **THEN** it exits non-zero without contacting the daemon
