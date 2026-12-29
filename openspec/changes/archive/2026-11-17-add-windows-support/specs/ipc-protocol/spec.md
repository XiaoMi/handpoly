# Spec Delta

## MODIFIED Requirements

### Requirement: Endpoint location

The IPC endpoint SHALL be, on Unix, a Unix domain socket at `${XDG_RUNTIME_DIR:-/tmp}/hand-<effective UID>/daemon.sock`; the directory holding it SHALL be private to the user and owned by it, and the socket path SHALL fit the platform's `sun_path` limit. On Windows the endpoint SHALL be a local named pipe whose name is derived only from the daemon state directory, so two state directories name two endpoints and no runtime directory can name a third; the pipe SHALL be created with the platform's default security descriptor, which reaches the user that created it and administrators. When the ownership of that directory cannot be established, the refusal SHALL take precedence over any report that no daemon is running, and SHALL name the path and both user ids.

#### Scenario: Endpoint honours the runtime directory

- **WHEN** a daemon runs on Unix with `XDG_RUNTIME_DIR` set
- **THEN** the socket exists under that directory, reachable only by the same user, in a directory only that user can enter

#### Scenario: Endpoint path exceeds the platform limit

- **WHEN** the resolved socket path on Unix is longer than the platform's `sun_path` allows
- **THEN** the command fails as `ipc-unavailable` with a message naming the limit and the actual length, instead of failing deep inside a socket call

#### Scenario: Runtime directory belongs to another user

- **WHEN** the runtime directory already exists on Unix and is owned by another user, as when an elevated shell keeps the caller's `XDG_RUNTIME_DIR`
- **THEN** the command refuses with `ipc-unavailable` naming the path and both user ids, and no daemon is started there

#### Scenario: Endpoint falls back without a runtime directory

- **WHEN** a daemon runs on Unix with `XDG_RUNTIME_DIR` unset
- **THEN** the socket is placed under `/tmp/hand-<effective UID>/`

#### Scenario: Endpoint follows the state directory on Windows

- **WHEN** a daemon runs on Windows
- **THEN** it answers a named pipe whose name is derived from its state directory, the pipe is created with the platform's default security descriptor (the creating user plus administrators), and changing `XDG_RUNTIME_DIR` between shells does not name a different endpoint

#### Scenario: Two state directories name two endpoints on Windows

- **WHEN** two daemons run on Windows with different state directories
- **THEN** each answers its own pipe and neither start collides with the other

## ADDED Requirements

### Requirement: Connect outcomes separate a missing daemon from a failed transport

A client's connection attempt SHALL report a missing daemon when the endpoint is absent or refuses the connection, and SHALL report `ipc-unavailable` with its detail for every other failure: a denied connect, an endpoint that exists but cannot be used, or a Windows pipe whose instances stay in use for the whole of that attempt's own budget. A connect that fails as `ipc-unavailable` SHALL NOT be a reason to start another daemon.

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

- **WHEN** the endpoint exists but the connect is denied, as when another user owns it
- **THEN** the command fails as `ipc-unavailable` with that detail rather than reporting that no daemon is running
