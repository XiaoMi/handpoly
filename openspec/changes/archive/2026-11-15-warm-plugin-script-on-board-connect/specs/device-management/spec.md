## RENAMED Requirements

- FROM: `### Requirement: A call whose exchange ends before both delimiters drops the REPL handle`
- TO: `### Requirement: An exchange that ends before both delimiters drops the REPL handle`

## MODIFIED Requirements

### Requirement: One REPL session per board

The daemon SHALL hold at most one REPL handle per board `hw_id`, opened by the first call or warm-up
that needs that board and kept with that board's session: not closed when a successful call ends, not
closed while idle, and closed when the session is forgotten or `hand daemon stop` runs. A raised
script, a warm-up whose delivery raised, and an expired budget SHALL keep it. The digest of the script
it last delivered SHALL be dropped with the handle.

#### Scenario: Two runs reuse the REPL handle

- **WHEN** `hand call step` finishes for a board and `hand call step` runs again for the same board
- **THEN** the second call uses the handle already held, and no second open of that port happens

#### Scenario: A raised script keeps the session

- **WHEN** a call fails because the function raised, and a `device status` then asks for the same board
- **THEN** the status is answered from the control handle that was never dropped, and the REPL handle is still held

#### Scenario: Stopping frees the REPL port

- **WHEN** `hand daemon stop` runs while a REPL handle is held
- **THEN** the handle is closed and another process can open that port

#### Scenario: A warmed board keeps its handle

- **WHEN** a warm-up delivered the script and a call follows for that board
- **THEN** the call uses the handle the warm-up opened, and no second open of that port happens

### Requirement: A lost board is dropped, not repaired

A session whose port disappears, whose request's open or exchange fails, or whose fresh enumeration
answers a different port for the same `hw_id` SHALL be closed and forgotten. The request that observed
it SHALL fail with its existing kind, and the next request for that board SHALL enumerate again and
open a new session. No exchange SHALL be retried or replayed inside a failed request. A warm-up
is not a request: its own control failure SHALL leave the session for the next request to judge.

#### Scenario: An unplug ends the session

- **WHEN** a board is unplugged while its session is held and a request for it is issued
- **THEN** the request reports the board as unreachable or fails as `device-provision-failed`, and the session is gone

#### Scenario: A replug is a new session

- **WHEN** a board comes back on a different port for the same `hw_id` and a request for it is issued
- **THEN** the daemon opens the newly enumerated port instead of reusing the old handle

#### Scenario: A failed write is not replayed

- **WHEN** an `fs.put` fails midway through a provision
- **THEN** the request fails, no block is re-sent, and re-running the command is the recovery

#### Scenario: A warm-up's control failure waits for a request

- **WHEN** a warm-up's control exchange fails and no request follows
- **THEN** nothing is reported, and the session is closed by the first request that observes the same failure

### Requirement: An exchange that ends before both delimiters drops the REPL handle

A call's or a warm-up's REPL exchange that ends without both `\x04` delimiters, when the budget did not
expire first - no raw prompt within its bound, a port that disappears mid-exchange, a malformed reply -
SHALL drop only the REPL handle and the digest it held, leaving the board's control handle and its
session in place, so the next call opens a fresh one and delivers the script again.

#### Scenario: A dead REPL is reopened

- **WHEN** a call fails because the raw prompt never arrived
- **THEN** the next call for that board opens the port again instead of reusing the dropped handle

#### Scenario: A warm-up's lost exchange is reopened

- **WHEN** a warm-up's exchange ends without both delimiters
- **THEN** the next call for that board opens the port again instead of reusing the handle the warm-up dropped

## ADDED Requirements

### Requirement: A warm-up is a turn of the board's session

A warm-up SHALL be one turn of the board's session, served in arrival order beside its pings,
publishes, reads and calls, so the board sees one exchange at a time. Its budget SHALL start at its own
first byte, so a call queued behind it keeps its full budget, and no turn SHALL reorder around it.

#### Scenario: A call behind a warm-up keeps its budget

- **WHEN** a call is queued while that board's warm-up runs
- **THEN** the call starts after it, and its 5 s budget starts at its own first byte

#### Scenario: One board, one exchange at a time

- **WHEN** a sweep warms a board while a publish for the same board is queued
- **THEN** both are served in arrival order on that board's session

### Requirement: The sweep forgets a board that stopped enumerating

The periodic sweep SHALL enumerate through the same enumeration a request performs, so a board absent
from it loses its session and its REPL handle at the next sweep, as a request that observed the
absence would. The next enumeration that reports that board SHALL open a new session and warm it
again.

#### Scenario: An unplugged board is forgotten between requests

- **WHEN** a board stops enumerating and no request asks for it
- **THEN** the next sweep drops its session and frees its REPL port

#### Scenario: A board that returns is warmed in a new session

- **WHEN** the board enumerates again after that
- **THEN** a new session is opened, the script is delivered, and the first call reports `injected: false`
