## RENAMED Requirements

- FROM: `### Requirement: A run whose exchange ends before both delimiters drops the REPL handle`
- TO: `### Requirement: A call whose exchange ends before both delimiters drops the REPL handle`

## MODIFIED Requirements

### Requirement: One REPL session per board

The daemon SHALL hold at most one REPL handle per board `hw_id`, opened by the first call that needs
that board and kept with that board's session: not closed when a successful call ends, not closed
while idle, and closed when the session is forgotten or `hand daemon stop` runs. A raised script and
an expired budget SHALL keep it. The digest of the script it last delivered SHALL be dropped with the
handle.

#### Scenario: Two runs reuse the REPL handle

- **WHEN** `hand call step` finishes for a board and `hand call step` runs again for the same board
- **THEN** the second call uses the handle already held, and no second open of that port happens

#### Scenario: A raised script keeps the session

- **WHEN** a call fails because the function raised, and a `device status` then asks for the same board
- **THEN** the status is answered from the control handle that was never dropped, and the REPL handle is still held

#### Scenario: Stopping frees the REPL port

- **WHEN** `hand daemon stop` runs while a REPL handle is held
- **THEN** the handle is closed and another process can open that port

### Requirement: A call whose exchange ends before both delimiters drops the REPL handle

A call whose REPL exchange ends without both `\x04` delimiters, when the budget did not expire first -
no raw prompt within its bound, a port that disappears mid-call, a malformed reply - SHALL drop only
the REPL handle and the digest it held, leaving the board's control handle and its session in place,
so the next call opens a fresh one and delivers the script again.

#### Scenario: A dead REPL is reopened

- **WHEN** a call fails because the raw prompt never arrived
- **THEN** the next call for that board opens the port again instead of reusing the dropped handle
