# Spec Delta

## Purpose

Keeps exactly one resident daemon per daemon state directory — normally one per user — so that work which must outlive a command runs outside the CLI process, and defines how that daemon is started, observed, claimed, stopped and where it reports. The state directory is the identity: `XDG_STATE_HOME` is a deliberate isolation switch, so two different state directories are two daemons by design, just as two users are. Endpoints are not identities: changing `XDG_RUNTIME_DIR` between shells must find the running daemon rather than start a second one, and when it cannot, the command says what to do instead of duplicating the daemon.

## ADDED Requirements

### Requirement: Start ensures a running daemon

`hand daemon start` SHALL leave a daemon running and answer with its state: when a daemon already answers the endpoint the command reports it and succeeds, and when none answers it starts one and waits until it answers.

#### Scenario: Start from nothing

- **WHEN** `hand daemon start` runs and no daemon is running
- **THEN** the command answers with the state of a running daemon, and that daemon keeps running after the command exits

#### Scenario: Start is idempotent

- **WHEN** `hand daemon start` runs twice in a row
- **THEN** both invocations exit `0` and report the same daemon process, and no second daemon is created

### Requirement: Status observes without side effects

`hand daemon status` SHALL report whether a daemon is running without starting one, and SHALL succeed in both cases.

#### Scenario: Status with no daemon

- **WHEN** `hand daemon status` runs and no daemon is running
- **THEN** it reports that no daemon is running, exits `0`, and neither an endpoint nor a daemon is created

#### Scenario: Status with a running daemon

- **WHEN** `hand daemon status` runs while a daemon is running
- **THEN** it reports that daemon's `pid`, `started_at`, `protocol` and endpoint, and leaves it running

### Requirement: Foreground start

`hand daemon start --foreground` SHALL run the daemon in the calling process until it is stopped, and SHALL fail when another daemon already answers the endpoint.

#### Scenario: Foreground start is refused while a daemon runs

- **WHEN** a daemon is running and `hand daemon start --foreground` runs
- **THEN** it exits non-zero with a structured error whose kind identifies the existing daemon, and the running daemon is unaffected

#### Scenario: Foreground start stops when asked

- **WHEN** `hand daemon start --foreground` is running and `hand daemon stop` runs
- **THEN** the foreground process exits successfully once the stop is answered

### Requirement: One daemon per state directory

At most one daemon SHALL be alive per daemon state directory, and it SHALL answer the endpoint recorded for that directory. Two different state directories SHALL be allowed to run one daemon each; two endpoints resolved under one state directory SHALL NOT produce a second daemon.

#### Scenario: Leftover endpoint is recovered

- **WHEN** a daemon was killed without cleanup, leaving its Unix socket path behind, and a daemon starts
- **THEN** the leftover path is replaced and the new daemon answers on it

#### Scenario: A daemon answers somewhere else

- **WHEN** the endpoint this shell resolved does not answer, but the socket path the daemon recorded does
- **THEN** the command fails with an error naming the path the daemon uses and the path this shell resolved, plus an instruction that reaches the running daemon when followed

#### Scenario: Concurrent starts produce one daemon

- **WHEN** two starts for the same state directory are issued at the same time
- **THEN** one serves and the other reports that a daemon is already running, and exactly one daemon process remains

#### Scenario: A second state directory is a second daemon

- **WHEN** the same user starts a daemon with a different state directory
- **THEN** a daemon runs for each state directory, because that switch was chosen deliberately

### Requirement: Daemon outlives its starter

A daemon started by `hand daemon start` SHALL survive the exit of the command that started it and of the terminal or console session it was started from, so later commands find it running.

#### Scenario: Terminal session ends

- **WHEN** the CLI that started the daemon exits and its terminal is closed
- **THEN** the daemon still answers, and a subsequent command reaches the same process

### Requirement: Daemon stops on request

`hand daemon stop` SHALL terminate the running daemon; after it, all in-memory state is lost and the next start creates a fresh daemon.

#### Scenario: Stop is observable

- **WHEN** `hand daemon stop` runs while a daemon is running, and `hand daemon status` runs afterwards
- **THEN** the stop reports success and the following status reports that no daemon is running

#### Scenario: Stop without a daemon

- **WHEN** `hand daemon stop` runs and no daemon is running
- **THEN** the command fails with a structured error whose kind identifies the missing daemon, and it does not start one

### Requirement: Detached daemon records diagnostics

A daemon started detached SHALL write its diagnostics to `$XDG_STATE_HOME/hand/daemon.log`, falling back to `$HOME/.local/state/hand/daemon.log` when `XDG_STATE_HOME` is unset; a foreground daemon writes to stderr instead, and neither keeps on-disk state besides the log, its endpoint and its lock file.

#### Scenario: Log file after a detached start

- **WHEN** a daemon is started detached on a host for the first time
- **THEN** the log file exists and records the start

#### Scenario: Foreground writes to stderr

- **WHEN** `hand daemon start --foreground` runs in a terminal
- **THEN** its diagnostics appear on stderr and no log file is required to read them

### Requirement: Startup wait is bounded

When the CLI starts a daemon, it SHALL wait a bounded time for the endpoint to answer and SHALL fail with a structured error naming the endpoint and the log path when it never does.

#### Scenario: Daemon never becomes ready

- **WHEN** a spawned daemon exits before answering or never answers within the wait budget
- **THEN** the command fails with a structured error that names the endpoint and the log file to inspect
