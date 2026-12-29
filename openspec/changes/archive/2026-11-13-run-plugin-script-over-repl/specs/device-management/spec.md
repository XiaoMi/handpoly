## MODIFIED Requirements

### Requirement: Requests for one board are serialized

Requests for one board SHALL be served one at a time in arrival order, including a `device.run`, which shares that board's session with its control-link work, and a request for one board SHALL NOT delay a request for a different board.

#### Scenario: Requests for one board queue

- **WHEN** two requests for the same board are issued while the first is running
- **THEN** the second waits for the first to finish, and neither interleaves with the other

#### Scenario: A run waits for a provision

- **WHEN** a `device.run` for a board is issued while that board's provision is between blocks
- **THEN** the run starts only after the provision's turn ends, and the board sees no REPL exchange during the write

#### Scenario: Another board does not wait

- **WHEN** a request for one board is running and a request for a different board arrives
- **THEN** the second board's request is served without waiting for the first

## ADDED Requirements

### Requirement: REPL port projection

Discovery SHALL expose, beside each enumerated board's `hw_id`, an operating-system port name for that board's MicroPython REPL, derived from the USB interface numbered 0 of the same vendor, product and serial, from one enumeration with the filters it already applies; when several ports report one `hw_id`, the answer SHALL be the name that sorts first. The projection SHALL open no port and SHALL add no port member to the `device list` result.

#### Scenario: The REPL interface is projected

- **WHEN** a board reports interface 0 as `/dev/ttyACM0` and interface 2 as `/dev/ttyACM1`, both with serial `05B8FFD649769855`
- **THEN** the REPL projection answers `05B8FFD649769855 → /dev/ttyACM0` while the control projection answers `/dev/ttyACM1`

#### Scenario: A board with no REPL interface

- **WHEN** a board enumerates its control interface but no interface 0
- **THEN** the REPL projection answers no entry for it, and the other projections are unchanged

#### Scenario: The device list keeps its shape

- **WHEN** `hand device list --json` answers after this projection exists
- **THEN** each entry still carries exactly `dut`, `hw_id`, `online` and `configured`, and no port

### Requirement: One REPL session per board

The daemon SHALL hold at most one REPL handle per board `hw_id`, opened by the first run that needs that board and kept with that board's session: not closed when a successful run ends, not closed while idle, and closed when the session is forgotten or `hand daemon stop` runs. A raised script and an expired budget SHALL keep it.

#### Scenario: Two runs reuse the REPL handle

- **WHEN** `hand plugin run` finishes for a board and `hand plugin run` runs again for the same board
- **THEN** the second run uses the handle already held, and no second open of that port happens

#### Scenario: A raised script keeps the session

- **WHEN** a run fails because the script raised, and a `device status` then asks for the same board
- **THEN** the status is answered from the control handle that was never dropped, and the REPL handle is still held

#### Scenario: Stopping frees the REPL port

- **WHEN** `hand daemon stop` runs while a REPL handle is held
- **THEN** the handle is closed and another process can open that port

### Requirement: A run whose exchange ends before both delimiters drops the REPL handle

A run whose REPL exchange ends without both `\x04` delimiters, when the budget did not expire first - no raw prompt within its bound, a port that disappears mid-run, a malformed reply - SHALL drop only the REPL handle, leaving the board's control handle and its session in place, so the next run opens a fresh one.

#### Scenario: A dead REPL is reopened

- **WHEN** a run fails because the raw prompt never arrived
- **THEN** the next run for that board opens the port again instead of reusing the dropped handle
