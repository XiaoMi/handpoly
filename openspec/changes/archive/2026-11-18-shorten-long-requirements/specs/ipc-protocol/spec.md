## MODIFIED Requirements

### Requirement: Endpoint location

The IPC endpoint SHALL be, on Unix, a Unix domain socket at
`${XDG_RUNTIME_DIR:-/tmp}/hand-<effective UID>/daemon.sock`, in a directory private to and owned
by the user, within the platform's `sun_path` limit; on Windows, a local named pipe named only
from the daemon state directory, created with the platform's default security descriptor. When
directory ownership cannot be established, the refusal SHALL take precedence over any no-daemon
report and SHALL name the path and both user ids.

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
