# Spec Delta

## MODIFIED Requirements


### Requirement: A device method answers once

The daemon SHALL serve `device.status`, `device.provision`, `device.read` and `device.run` beside `device.list`. A method SHALL complete the whole board command before answering, and a daemon that does not implement one of them SHALL answer `unknown-method` without opening a port.

#### Scenario: An older daemon refuses without touching the board

- **WHEN** a client calls `device.provision` on a daemon that does not implement it
- **THEN** the answer is `unknown-method` and no port was opened for it

#### Scenario: A read is refused by an older daemon

- **WHEN** a client calls `device.read` on a daemon that predates it
- **THEN** the answer is `unknown-method` and no port was opened for it

#### Scenario: A run is refused by an older daemon

- **WHEN** a client calls `device.run` on a daemon that predates it
- **THEN** the answer is `unknown-method` and no port was opened for it

