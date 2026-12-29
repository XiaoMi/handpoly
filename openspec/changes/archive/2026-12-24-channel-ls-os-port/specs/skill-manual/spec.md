# Spec Delta

## MODIFIED Requirements

### Requirement: The manual states how a board declares its channels

The manual SHALL state that a board declares the channels it carries, that a locator
names a logical channel rather than a USB device, that a locator's word names the
channel and decides nothing else, and that the daemon binds only the channels the board
declares. It SHALL state that a channel's `transport` says what protocol its bytes speak
and that the host also reports its `port`, its OS serial port name or `null`. It SHALL state that the
host keeps no per-board file of its own.

#### Scenario: The locator wording is free of devices

- **WHEN** an agent reads the manual's channel section
- **THEN** it finds that a locator names a channel of the board and that no device model is named as the locator

#### Scenario: The word decides nothing

- **WHEN** an agent reads the manual's channel section
- **THEN** it finds that a locator's word names the channel and that no setting rule or behavior follows from it

#### Scenario: No host-side per-board file is promised

- **WHEN** an agent reads the manual
- **THEN** it finds that the host keeps no per-board file of its own

#### Scenario: The port a channel reports

- **WHEN** an agent reads the manual's channel section
- **THEN** it finds that, alongside the channel's name, state and throughput rate, the host reports its `port` as the OS serial port name that carries it when it has one and `null` otherwise, and that a `port` name is mapping information rather than a promise that an external tool may open that port while the daemon captures it

#### Scenario: The listing's port column is described

- **WHEN** an agent reads the manual's `channel ls` paragraph
- **THEN** it finds the `PORT` column named, OS spellings such as `COM5`, `/dev/ttyUSB0` and `/dev/ttyACM1`, and `-` for a channel with no dedicated OS serial port
