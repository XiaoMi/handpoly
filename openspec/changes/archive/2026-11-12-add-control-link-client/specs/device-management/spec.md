# Spec Delta

## ADDED Requirements

### Requirement: Control port projection

Discovery SHALL expose, beside each enumerated board's `hw_id`, an operating-system port name for
that board, derived from one enumeration with the filters it already applies; when several ports
report one `hw_id`, the answer SHALL be the name that sorts first. The projection SHALL open no
port, SHALL branch on no platform's device-path convention, and SHALL add no port member to the
`device list` result.

#### Scenario: A board's port is projected

- **WHEN** a HAND control interface enumerates as `/dev/ttyACM1` with serial `05B8FFD649769855`
- **THEN** the projection answers `05B8FFD649769855 → /dev/ttyACM1`

#### Scenario: Repeated reports of one board collapse

- **WHEN** the host lists two ports for one `hw_id`, as `/dev/ttyACM1` and `/dev/ttyACM2`
- **THEN** the projection answers one entry, choosing the port name that sorts first so the answer does not depend on enumeration order

#### Scenario: The device list keeps its shape

- **WHEN** `hand device list --json` answers after this projection exists
- **THEN** each entry still carries exactly `dut`, `hw_id`, `online` and `configured`, and no port

### Requirement: Live board status

`hand device status [--dut <DUT>] [--json]` SHALL report one live reading per enumerated HAND board,
taken by opening the port the projection answers for that board, exchanging one `ping` and closing
it. `--dut` SHALL select one board by configured alias or enumerated `hw_id`, and SHALL also report
a configured DUT whose board is not enumerated. The command SHALL run no periodic probe, keep no
cache, start no background work and call no daemon method.

#### Scenario: One reading per online board

- **WHEN** two HAND boards enumerate and the command runs without `--dut`
- **THEN** its result holds both boards, each with one exchange performed against its own port

#### Scenario: The DUT is selected

- **WHEN** the command runs with `--dut` naming a configured alias
- **THEN** its result holds that one board, reported under that alias

#### Scenario: The named board is not connected

- **WHEN** `--dut` names a configured DUT whose board does not enumerate
- **THEN** the result holds that entry with `online` false and `reachable` false

#### Scenario: The selector matches nothing

- **WHEN** `--dut` names neither a configured alias nor an enumerated `hw_id`
- **THEN** the command fails as `channel-not-found` with a hint naming both spellings it accepts, and prints no result

#### Scenario: Nothing is polled or cached

- **WHEN** the command runs twice
- **THEN** it performs two independent readings and starts no daemon

### Requirement: Live status entries

Every entry SHALL carry `dut`, `hw_id`, `online`, `configured` and `reachable`. When `reachable` is
true the entry SHALL also carry the board's `protocol`, `firmware`, `uptime` as an unsigned integer
count of milliseconds, and `mp_runtime` with its `heartbeat`; when it is false those four members
SHALL be absent and the entry SHALL carry an `error` string instead. `reachable` SHALL be true
exactly when a `ping` result arrived.

#### Scenario: A reachable board's entry

- **WHEN** a board answers `ping`
- **THEN** its entry carries `protocol` `0`, the board's `firmware`, its `hw_id`, its `uptime` and `mp_runtime.heartbeat`, and no `error`

#### Scenario: An unreachable board's entry

- **WHEN** the projected port cannot be opened, the projection answered no port for that DUT, or nothing answers within the budget
- **THEN** the entry carries `reachable` false and an `error` string, and omits `protocol`, `firmware`, `uptime` and `mp_runtime`

#### Scenario: An answering failure is not a reading

- **WHEN** the board answers `ping` with an error kind, such as firmware that does not implement it
- **THEN** the entry carries `reachable` false and an `error` naming that kind and message, because no result arrived

#### Scenario: A board with no port says so

- **WHEN** a configured DUT is reported and the projection answered no port for it
- **THEN** its `error` is `no control port enumerated`

#### Scenario: A silent board names its budget

- **WHEN** the port opens but nothing answers within the budget
- **THEN** its `error` is `no response within 1000 ms`

### Requirement: Live status output

With `--json` the command SHALL print one object whose `devices` array holds the entries sorted by
`dut` then `hw_id`. Its default mode SHALL print one table with `DUT`, `HW_ID`, `FIRMWARE`, `UPTIME`
and `HEARTBEAT`; an unreachable board's row SHALL carry `unreachable` in `FIRMWARE`, `-` in `UPTIME`
and `HEARTBEAT`, and one line on stderr SHALL name that board and its reason. stdout SHALL carry the
table alone.

#### Scenario: JSON is one sorted object

- **WHEN** the command runs with `--json`
- **THEN** stdout parses as one object whose `devices` array is sorted by `dut`, then `hw_id`, and carries nothing else

#### Scenario: The default table

- **WHEN** the command runs with a reachable board and without `--json`
- **THEN** stdout is a table headed `DUT`, `HW_ID`, `FIRMWARE`, `UPTIME`, `HEARTBEAT` carrying that board's live values

#### Scenario: An unreachable row is annotated

- **WHEN** a board cannot be read
- **THEN** its row carries `unreachable` in `FIRMWARE` and `-` in `UPTIME` and `HEARTBEAT`, and one stderr line names the board and the reason

### Requirement: Live status exit codes

The command SHALL exit `0` when at least one HAND board enumerated and, with `--dut`, the named DUT
is reachable. It SHALL exit non-zero when no HAND board enumerated, when the named DUT is
unreachable, or when discovery itself fails, and a discovery failure SHALL leave stdout empty
instead of printing a partial table.

#### Scenario: No board enumerates

- **WHEN** no HAND board enumerates and no `--dut` is given
- **THEN** the command exits non-zero and its JSON output is `{"devices":[]}`

#### Scenario: The named board does not answer

- **WHEN** `--dut` names a board that is not connected or does not answer
- **THEN** the command reports that entry and exits non-zero

#### Scenario: An unnamed board is unreachable

- **WHEN** several boards enumerate and one cannot be read, without `--dut`
- **THEN** the command reports every board, annotates the unreadable one, and exits `0`

#### Scenario: Discovery fails

- **WHEN** the identity configuration or USB enumeration fails
- **THEN** the command exits non-zero as `config-invalid` or `device-discovery-failed` and stdout stays empty
