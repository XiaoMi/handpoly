# Spec Delta

## ADDED Requirements

### Requirement: Tests share one daemon slot
CLI integration tests SHALL NOT redirect the daemon's state directory: every test binary SHALL use the real per-user location for the daemon's lock, log and endpoint, and SHALL serialize every test that binds that endpoint or starts a daemon behind one process-wide mutex. Taking the slot MAY stop a daemon already running there, and a test SHALL leave the slot free with the daemon confirmed stopped.

#### Scenario: A test takes the slot from a running daemon

- **WHEN** a developer's daemon is running and a test that starts a daemon begins
- **THEN** the test stops that daemon first, runs against the one it started, and leaves no daemon running

#### Scenario: Two tests need the endpoint

- **WHEN** two tests of one binary each bind the endpoint or start a daemon
- **THEN** one holds the slot until its checked shutdown completes and the other waits, so two listeners never share the endpoint

#### Scenario: Nothing is written outside the user's state directory

- **WHEN** a test binary runs
- **THEN** no lock, log or endpoint is created outside the user's state directory and the test's own scratch root
