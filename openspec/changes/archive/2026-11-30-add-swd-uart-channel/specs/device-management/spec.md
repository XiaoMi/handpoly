# Spec Delta

## ADDED Requirements

### Requirement: DUT serial port projection
Discovery SHALL expose, beside each enumerated board's `hw_id`, an operating-system port name for that board's DUT serial interface, derived from the USB interface numbered 6 of the same vendor, product and serial, from one enumeration with the filters it already applies. A board without that interface SHALL have no entry. The projection SHALL open no port and SHALL add no port member to the `device list` result.

#### Scenario: The DUT serial interface is projected

- **WHEN** a board reports interface 0 as `/dev/ttyACM0`, interface 2 as `/dev/ttyACM1` and interface 6 as `/dev/ttyACM2`, all with serial `05B8FFD649769855`
- **THEN** the DUT serial projection answers `05B8FFD649769855 → /dev/ttyACM2`, while the REPL and control projections answer `/dev/ttyACM0` and `/dev/ttyACM1`

#### Scenario: A board without the DUT serial interface

- **WHEN** a board enumerates its REPL and control interfaces but no interface 6
- **THEN** the DUT serial projection answers no entry for it, and the REPL and control projections are unchanged

#### Scenario: Repeated reports of one board collapse

- **WHEN** the host lists two ports with the serial of one `hw_id` as interface 6, as `/dev/ttyACM2` and `/dev/ttyACM3`
- **THEN** the projection answers one entry, choosing the port name that sorts first so the answer does not depend on enumeration order

#### Scenario: The device list keeps its shape

- **WHEN** `hand device list --json` answers after this projection exists
- **THEN** each entry still carries exactly `dut`, `hw_id`, `online` and `configured`, and no port
