# Spec Delta

## ADDED Requirements

### Requirement: One daemon per OS user
At most one daemon SHALL be alive per OS user, and it SHALL be the daemon of that user's state directory: `$HOME/.local/state/hand` on Unix and `%LOCALAPPDATA%\hand` on Windows. No environment variable SHALL redirect it: `XDG_STATE_HOME` and `XDG_RUNTIME_DIR` are not read, and Windows does not consult `HOME`. Two OS users are two daemons by design.

#### Scenario: The state directory follows the OS user

- **WHEN** `hand daemon status` runs on Unix with `HOME` set, and on Windows with `LOCALAPPDATA` set, in each case with `XDG_STATE_HOME`, `XDG_RUNTIME_DIR` and, on Windows, `HOME` set to other directories
- **THEN** it probes the endpoint under `$HOME/.local/state/hand` on Unix and under `%LOCALAPPDATA%\hand` on Windows, and nothing is created under any of the other directories

#### Scenario: A location that cannot be resolved is refused

- **WHEN** no `HOME` is set on Unix, or no `LOCALAPPDATA` on Windows
- **THEN** every command that needs the daemon fails as `ipc-unavailable` naming the missing variable and the lock file it would have used, and no daemon is started

#### Scenario: Leftover endpoint is recovered

- **WHEN** a daemon was killed without cleanup, leaving its Unix socket path behind, and a daemon starts
- **THEN** the leftover path is replaced and the new daemon answers on it

#### Scenario: A leftover endpoint is already gone on Windows

- **WHEN** a daemon was killed without cleanup on Windows and a daemon starts for the same user
- **THEN** the new daemon binds that name afresh and answers on it, with no stale filesystem entry to remove first

#### Scenario: Concurrent starts produce one daemon

- **WHEN** two starts for the same user are issued at the same time
- **THEN** one serves and the other reports that a daemon is already running, and exactly one daemon process remains

### Requirement: The state directory is private and holds everything
The lock file, the detached daemon's log and, on Unix, the endpoint SHALL live in the user's state directory, which SHALL be private to that user: mode `0700` on Unix, and on Windows the access control it inherits under `%LOCALAPPDATA%`.

#### Scenario: The directory is created private

- **WHEN** a daemon starts and the state directory did not exist
- **THEN** the directory exists afterwards with mode `0700` on Unix, holding the lock file, the log and, on Unix, the socket

### Requirement: A held lock is never spawned against
When no daemon answers the endpoint, a command that would start one SHALL first probe the state directory's lock. With the lock held it SHALL NOT spawn a daemon: it keeps probing the endpoint within the startup budget and reports the daemon once it answers, or fails naming the lock and the log when it never does.

#### Scenario: The holder is still starting

- **WHEN** a daemon has taken the lock but not yet answered, and another command that needs a daemon runs
- **THEN** no second daemon is spawned, and the command reports the first daemon once it answers

#### Scenario: The holder never answers

- **WHEN** the lock is held, nothing answers the endpoint, and the startup budget expires
- **THEN** the command fails with a structured error naming the lock file and the log, and no daemon was spawned

#### Scenario: The lock is free

- **WHEN** nothing answers the endpoint and the lock is free
- **THEN** the command starts a daemon and waits for it as it does today

### Requirement: A live endpoint is never removed
A starting daemon SHALL remove the socket path only when nothing answers on it. A socket that answers belongs to a daemon, SHALL be left in place, and the newcomer SHALL exit reporting that a daemon already answers.

#### Scenario: A stale socket is replaced

- **WHEN** a socket path exists and refuses the connection, and a daemon starts
- **THEN** the path is removed, the new daemon binds it and answers on it

#### Scenario: A socket that answers is kept

- **WHEN** a socket path exists and answers, and a daemon starts with the lock free
- **THEN** the newcomer neither removes nor rebinds the path and exits reporting that a daemon already answers

## MODIFIED Requirements

### Requirement: Start ensures a running daemon
`hand daemon start` SHALL leave a daemon running and answer with its state: when a daemon already answers the endpoint the command reports it and succeeds, when none answers and the lock is free it starts one and waits until it answers, and when the lock is held it starts none and reports the holder once it answers.

#### Scenario: Start from nothing

- **WHEN** `hand daemon start` runs and no daemon is running
- **THEN** the command answers with the state of a running daemon, and that daemon keeps running after the command exits

#### Scenario: Start is idempotent

- **WHEN** `hand daemon start` runs twice in a row
- **THEN** both invocations exit `0` and report the same daemon process, and no second daemon is created

#### Scenario: Start against a held lock

- **WHEN** `hand daemon start` runs while the lock is held and nothing yet answers the endpoint
- **THEN** the command spawns no daemon and exits `0` with the state of the daemon that holds the lock

### Requirement: Detached daemon records diagnostics
A daemon started detached SHALL write its diagnostics to `$HOME/.local/state/hand/daemon.log` on Unix and to `%LOCALAPPDATA%\hand\daemon.log` on Windows; a foreground daemon writes to stderr instead, and neither keeps on-disk state besides the log, its endpoint and its lock file.

#### Scenario: Log file after a detached start

- **WHEN** a daemon is started detached on a host for the first time
- **THEN** the log file exists in the state directory and records the start

#### Scenario: Log file after a detached start on Windows

- **WHEN** a daemon is started detached on Windows with `XDG_STATE_HOME` and `HOME` set to other directories
- **THEN** the log file exists under `%LOCALAPPDATA%\hand\` and records the start, and nothing is written under either other directory

#### Scenario: Foreground writes to stderr

- **WHEN** `hand daemon start --foreground` runs in a terminal
- **THEN** its diagnostics appear on stderr and no log file is required to read them

## REMOVED Requirements

### Requirement: One daemon per state directory
**Reason**: The state directory was redirectable by `XDG_STATE_HOME` and, on Windows, by `HOME`, so two environments of one user - two shells, an agent's sandboxed shell, a test fixture - were two daemons by design, although the daemon holds the board. The endpoint was a second concept that the endpoint record and the "answers elsewhere" error bridged.

**Migration**: Set no `XDG_STATE_HOME` or `XDG_RUNTIME_DIR` for `hand`; the daemon of `$HOME/.local/state/hand` (Unix) or `%LOCALAPPDATA%\hand` (Windows) is the only one. Stop a daemon still running from an old location before upgrading: the new build does not look there.
