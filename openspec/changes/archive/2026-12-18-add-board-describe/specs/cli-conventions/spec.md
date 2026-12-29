# Spec Delta

## ADDED Requirements

### Requirement: A locator names a channel of the board that carries it

One locator name MAY be carried by different devices on different boards. A command that
names a locator the bound board does not declare SHALL fail as `channel-not-found` and name
the channels the board declares.

#### Scenario: The same name on two boards

- **WHEN** one board carries its channel `serial:0` on a bridge device and another board carries `serial:0` on its own interface
- **THEN** both boards report the locator `serial:0` and neither report names the device

#### Scenario: A locator the board lacks

- **WHEN** a command names `serial:0` on a board whose channels are `swd:0` alone
- **THEN** the command fails as `channel-not-found` and names the channels the board has

#### Scenario: A locator beyond today's five

- **WHEN** a board declares the channel `serial:4` and a command names it
- **THEN** the command addresses that channel and reports the locator `serial:4`
