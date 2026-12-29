# Spec Delta

## ADDED Requirements

### Requirement: A channel locator names a channel, not a device

A channel locator a command reports or accepts SHALL name a logical channel of the board
it operates on, and SHALL NOT name the USB device that carries it. Its spelling SHALL be the
one `control-link` defines, so a command accepts every well-formed locator and refuses a
value that is not a locator.

#### Scenario: The command reports the locator, not the device

- **WHEN** a command reports a channel that a bridge interface carries
- **THEN** it reports that channel's locator and names no device model

#### Scenario: A locator the board does not have

- **WHEN** a command names `serial:4` on a board whose channels are `serial:0` through `serial:3` and `swd:0`
- **THEN** the command fails as `channel-not-found` and names the channels the board has

#### Scenario: A value that is not a locator

- **WHEN** a command names `serial:00`
- **THEN** the command fails as `channel-not-found` and addresses no channel
