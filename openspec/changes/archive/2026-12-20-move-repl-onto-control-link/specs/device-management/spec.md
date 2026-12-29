# Spec Delta



## REMOVED Requirements

### Requirement: One REPL session per board
**Reason**: The REPL handle was an opened serial port; the REPL now travels the control session's `repl:0` stream, so there is no port to open, keep idle or free, and the requirement's scenarios describe ports that no longer exist.

**Migration**: The ADDED requirement `One REPL session per control session` states the same one-exchange-at-a-time and digest rules over the control session's stream; `hand daemon stop` still ends it.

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

**Reason**: The firmware no longer exposes a REPL CDC interface, so no USB interface numbered 0 carries the MicroPython REPL and there is no REPL port to project.

**Migration**: Discovery projects the control port only; the MicroPython REPL is bound as the board's declared `repl:0` control-endpoint channel, as `channel-management` specifies.


## MODIFIED Requirements

### Requirement: Configured and implicit discovery

Discovery SHALL include one entry per enumerated HAND board. A board whose cached package
validated uses its package's `model` as `dut` and reports `configured` true; any other board
forms an implicit DUT with `dut` equal to `hw_id` and `configured` false. No host file SHALL
contribute an entry, and a board that does not enumerate SHALL NOT be listed.

#### Scenario: Unconfigured board is connected

- **WHEN** board `05B8FFD649769855` enumerates and publishes no valid package
- **THEN** the list contains `{ "dut": "05B8FFD649769855", "hw_id": "05B8FFD649769855", "online": true, "configured": false }`

#### Scenario: Configured board is offline

- **WHEN** a board that published a package does not enumerate
- **THEN** the list does not contain it, because nothing on the host declares a board

#### Scenario: Configured online board is not duplicated

- **WHEN** a board's control interface enumerates and its cached package validated
- **THEN** one entry reconciles the package's `model` and the hardware identity, with no
  per-interface duplicates

### Requirement: An exchange that ends before both delimiters drops the REPL session state

A call's or a warm-up's REPL exchange that ends without both `\x04` delimiters, when the budget did not
expire first - no raw prompt within its bound, a malformed reply - SHALL drop only the REPL session
state and the digest it held, leaving the board's control handle and its session in place, so the next
call runs a fresh exchange and delivers the script again. A control link that fails mid-exchange is the
session's own loss and follows the lost-board rule instead of this one.

#### Scenario: A dead REPL is reopened

- **WHEN** a call fails because the raw prompt never arrived
- **THEN** the next call for that board runs a fresh exchange instead of reusing the dropped state

#### Scenario: A warm-up's lost exchange is reopened

- **WHEN** a warm-up's exchange ends without both delimiters
- **THEN** the next call for that board runs a fresh exchange instead of reusing the state the warm-up dropped

#### Scenario: A link failure ends the whole session

- **WHEN** the board's control link fails mid-exchange
- **THEN** the whole session is dropped and forgotten, and the next request for the board opens a new one

### Requirement: The sweep forgets a board that stopped enumerating

The periodic sweep SHALL enumerate through the same enumeration a request performs, so a board absent
from it loses its session and its REPL session state at the next sweep, as a request that observed the
absence would. The next enumeration that reports that board SHALL open a new session and warm it
again.

#### Scenario: An unplugged board is forgotten between requests

- **WHEN** a board stops enumerating and no request asks for it
- **THEN** the next sweep drops its session and its REPL session state

#### Scenario: A board that returns is warmed in a new session

- **WHEN** the board enumerates again after that
- **THEN** a new session is opened, the script is delivered, and the first call reports `injected: false`

### Requirement: The package is read once per session

The daemon SHALL read a board's `/product/plugin.pkg` once per control session, at the
first enumeration that reports the board's control port, and SHALL keep the bytes and the
result of validating them in memory for that session. Cache fill SHALL require nothing beyond
the control port and SHALL be independent of whether a script warm-up is due.

#### Scenario: The first enumeration reads the package

- **WHEN** a board enumerates for the first time in a daemon session
- **THEN** one `fs.get` of `/product/plugin.pkg` is performed on its control session and no
  document-dependent request performs its own read; explicit `device.read` remains an exception

#### Scenario: A control-only board is cached

- **WHEN** a board enumerates its control port
- **THEN** its package is still read and cached once, list derives `dut` and `configured` from
  it, and the cache fill runs independently of any script warm-up

#### Scenario: A replugged board is read again

- **WHEN** a board stops enumerating and later enumerates again in the same daemon session
- **THEN** the package is read once more at the new session's first enumeration

### Requirement: The warm-up delivers the board's script

The daemon SHALL warm a board unprompted, once per session for this trigger, at the first
enumeration that reports its control port, with the cached package's
script section. The warm-up SHALL consult no working directory, because no request triggered
it. A request that resolves a local document SHALL deliver that document's script when its
bytes differ from the session's held digest, exactly as the delivery rule already prescribes.

#### Scenario: A matching local document is warmed

- **WHEN** a board enumerates, and a `hand call` from a directory holding a matching `.hand/plugin.json`
  follows
- **THEN** the warm-up delivered the package's script, the call delivers the local script because its
  bytes differ, and the call reports `injected` `true` and `source` `local`

#### Scenario: A mismatching model warms nothing extra

- **WHEN** a board is warmed from its package and a `hand call` from a directory whose `.hand/plugin.json`
  declares a `model` the package does not follows
- **THEN** the call fails as `config-invalid` naming both models, and the warm-up's delivery stands

## ADDED Requirements

### Requirement: One REPL session per control session

The daemon SHALL hold at most one REPL session per board `hw_id` with that board's control session: at
most one raw-REPL exchange over the board's `repl:0` stream at a time, begun by the first call or
warm-up that needs the board, with no second serial port opened for the REPL. It lives while the
board's control session lives, and a raised script, a warm-up whose delivery raised, and an expired
budget keep it. The digest of the script last delivered is dropped when the REPL session ends.

#### Scenario: Two runs reuse the REPL session

- **WHEN** `hand call step` finishes for a board and `hand call step` runs again for the same board
- **THEN** the second call runs in the session the first used, over the already-open `repl:0` stream, and no second open of any port happens

#### Scenario: A raised script keeps the session

- **WHEN** a call fails because the function raised, and a `device status` then asks for the same board
- **THEN** the status is answered from the control handle that was never dropped, and the REPL session and its digest are still held

#### Scenario: Stopping ends the REPL session

- **WHEN** `hand daemon stop` runs while a REPL session is held
- **THEN** the session is closed and another process can open the board's control port

#### Scenario: A warmed board keeps its session

- **WHEN** a warm-up delivered the script and a call follows for that board
- **THEN** the call runs in the session the warm-up used, and no second open of any port happens

## RENAMED Requirements

- FROM: ### Requirement: An exchange that ends before both delimiters drops the REPL handle
- TO: ### Requirement: An exchange that ends before both delimiters drops the REPL session state


