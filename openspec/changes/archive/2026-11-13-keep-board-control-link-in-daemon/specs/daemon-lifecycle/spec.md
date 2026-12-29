## MODIFIED Requirements

### Requirement: Daemon stops on request

`hand daemon stop` SHALL terminate the running daemon; after it, all in-memory state is lost, every board session it held is closed, and the next start creates a fresh daemon. A request that completed before the daemon began stopping SHALL be answered normally, and a request still running when the shutdown grace ends SHALL report no success.

#### Scenario: Stop is observable

- **WHEN** `hand daemon stop` runs while a daemon is running, and `hand daemon status` runs afterwards
- **THEN** the stop reports success and the following status reports that no daemon is running

#### Scenario: Stop without a daemon

- **WHEN** `hand daemon stop` runs and no daemon is running
- **THEN** the command fails with a structured error whose kind identifies the missing daemon, and it does not start one

#### Scenario: Stop frees the boards

- **WHEN** the daemon held a board's control port and `hand daemon stop` runs
- **THEN** the port is closed, and another host process can open it afterwards

#### Scenario: An unfinished request reports no success

- **WHEN** a `device.provision` is still running when the shutdown grace ends
- **THEN** no success answer reaches the client, and the session and its port are closed
