# IPC Protocol Spec Delta

## MODIFIED Requirements

### Requirement: Concurrent clients

The daemon SHALL serve several client connections at the same time; one client's connection or lifetime SHALL NOT block another's requests. Cancelling a pending read when another operation completes SHALL NOT lose bytes already read or report a peer closure. Requests pipelined behind an ordinary running request SHALL remain ordered and SHALL NOT be discarded when that request completes.

#### Scenario: Two clients at once

- **WHEN** two clients hold connections at the same time
- **THEN** both receive their own responses, and closing one leaves the other usable

#### Scenario: Slow requests do not manufacture peer closure

- **WHEN** a connected client issues successive slow requests and the pending next-line read is cancelled as each dispatch completes
- **THEN** every request receives its own response and the connection remains usable, on both Unix sockets and Windows named pipes

#### Scenario: A partly read request survives cancellation

- **WHEN** an ordinary connection has already read a fragment of the next request without its terminating newline and the current dispatch completes
- **THEN** that fragment remains available, and completing the line causes exactly one response for the next request without lost or duplicated bytes

#### Scenario: Requests pipelined behind a running request

- **WHEN** a connected client writes several complete requests behind a running board operation
- **THEN** each request with an id receives its own response in arrival order after the earlier operation, without a discarded buffered line or duplicated request
