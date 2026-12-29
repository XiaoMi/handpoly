# Spec Delta

## ADDED Requirements

### Requirement: Endpoint lives in the state directory
The IPC endpoint SHALL be `<state directory>/daemon.sock` on Unix, where the state directory is `$HOME/.local/state/hand`, readable and writable by that user alone; on Windows a local named pipe named only from the state directory, created with the platform's default security descriptor. No ownership comparison SHALL gate either, and no runtime directory SHALL be consulted.

#### Scenario: A set runtime directory is ignored

- **WHEN** a daemon runs on Unix with `XDG_RUNTIME_DIR` set
- **THEN** the socket exists at `<state directory>/daemon.sock` with mode `0600`, and nothing is created under `XDG_RUNTIME_DIR` or `/tmp`

#### Scenario: Endpoint path exceeds the platform limit

- **WHEN** the socket path under the user's state directory is longer than the platform allows
- **THEN** the daemon does not start and the command reports `ipc-unavailable` naming that path and saying the state directory is what must be shorter, instead of failing deep inside a socket call

#### Scenario: Endpoint follows the state directory on Windows

- **WHEN** a daemon runs on Windows
- **THEN** it answers a named pipe whose name is derived from its state directory, the pipe is created with the platform's default security descriptor (the creating user plus administrators), and neither `XDG_RUNTIME_DIR` nor `HOME` names a different endpoint

## MODIFIED Requirements

### Requirement: Connect outcomes separate a missing daemon from a failed transport
A client's connection attempt SHALL report a missing daemon when the endpoint is absent or refuses the connection, and SHALL report `ipc-unavailable` with its detail for every other failure: a connect the endpoint denies, a socket the environment forbids the client to create, an endpoint that exists but cannot be used, or a Windows pipe whose instances stay in use for the whole of that attempt's own budget. A connect that fails as `ipc-unavailable` SHALL NOT be a reason to start another daemon.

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

- **WHEN** the endpoint exists but the connect is denied, as when another user started the daemon
- **THEN** the command fails as `ipc-unavailable` naming the endpoint and saying the daemon was started by another user, rather than reporting that no daemon is running

#### Scenario: The environment forbids Unix sockets

- **WHEN** on Unix the client cannot create a socket at all, as under a sandbox that blocks Unix sockets
- **THEN** the command fails as `ipc-unavailable` with a hint that this environment forbids Unix sockets and the daemon has to be reached from outside it, rather than a hint pointing at the daemon log

## REMOVED Requirements

### Requirement: Endpoint location
**Reason**: The endpoint was a concept separate from the daemon's identity: a runtime directory, an effective-uid directory under `/tmp` when none was set, an ownership check guarding that world-writable fallback, and a derived `sun_path` limit to refuse a long path before the kernel did. With the state directory as the identity, the endpoint lives in it, the directory's mode is the whole access rule and the kernel is the judge of length.

**Migration**: A client or daemon that relied on `XDG_RUNTIME_DIR` finds the endpoint at `<state directory>/daemon.sock` instead; the `/tmp/hand-<uid>/` directory a previous build created is no longer read or written and can be removed.
