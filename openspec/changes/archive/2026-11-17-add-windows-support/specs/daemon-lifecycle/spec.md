# Spec Delta

## MODIFIED Requirements

### Requirement: One daemon per state directory

At most one daemon SHALL be alive per daemon state directory, and it SHALL answer the endpoint recorded for that directory. On Unix that endpoint is the socket path the state directory records in `daemon.endpoint`, beside its lock file; on Windows it is the pipe whose name is derived from the state directory, recorded the same way. Two different state directories SHALL be allowed to run one daemon each; two endpoints resolved under one state directory SHALL NOT produce a second daemon.

#### Scenario: Leftover endpoint is recovered

- **WHEN** a daemon was killed without cleanup, leaving its Unix socket path behind, and a daemon starts
- **THEN** the leftover path is replaced and the new daemon answers on it

#### Scenario: A leftover endpoint is already gone on Windows

- **WHEN** a daemon was killed without cleanup on Windows and a daemon starts for the same state directory
- **THEN** the new daemon binds that name afresh and answers on it, with no stale filesystem entry to remove first

#### Scenario: A daemon answers somewhere else

- **WHEN** on Unix the endpoint this shell resolved does not answer, but the socket path the daemon recorded does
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

#### Scenario: Console session ends on Windows

- **WHEN** the CLI that started the daemon exits on Windows and the console it was started from is closed or its interrupt is raised
- **THEN** the daemon still answers, and a subsequent command reaches the same process

### Requirement: Detached daemon records diagnostics

A daemon started detached SHALL write its diagnostics to `$XDG_STATE_HOME/hand/daemon.log`, falling back to `$HOME/.local/state/hand/daemon.log` when `XDG_STATE_HOME` is unset, and on Windows falling back to `%LOCALAPPDATA%\hand\daemon.log` when neither `XDG_STATE_HOME` nor `HOME` names a location; a foreground daemon writes to stderr instead, and neither keeps on-disk state besides the log, its endpoint and its lock file.

#### Scenario: Log file after a detached start

- **WHEN** a daemon is started detached on a host for the first time
- **THEN** the log file exists and records the start

#### Scenario: Log file after a detached start on Windows

- **WHEN** a daemon is started detached on Windows with neither `XDG_STATE_HOME` nor `HOME` set
- **THEN** the log file exists under `%LOCALAPPDATA%\hand\` and records the start

#### Scenario: Foreground writes to stderr

- **WHEN** `hand daemon start --foreground` runs in a terminal
- **THEN** its diagnostics appear on stderr and no log file is required to read them
