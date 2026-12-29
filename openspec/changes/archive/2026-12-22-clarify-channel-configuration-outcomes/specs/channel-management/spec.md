# Spec Delta

## MODIFIED Requirements

### Requirement: A channel command waits for the board's description

When the board description is unknown, a channel command SHALL wait a bounded
time. No answer in time or a non-description SHALL fail as
`channel-attribution-ambiguous`. `unsupported-method` SHALL say channel
description is unsupported and firmware needs upgrading; other failures SHALL
say the description could not be obtained and advise checking the connection or
board state. Multiple enumerated HAND boards SHALL fail as
`channel-attribution-ambiguous` without querying any board.

#### Scenario: The first command waits and succeeds

- **WHEN** a channel command runs right after a board was plugged in
- **THEN** it waits for the board's description and binds the channels the board declares

#### Scenario: A board that never answers

- **WHEN** the board does not answer the description request within the bound
- **THEN** the command fails as `channel-attribution-ambiguous`, says the board description could not be obtained, and directs the user to check the connection or board state

#### Scenario: Two boards are refused without a read

- **WHEN** two distinct online HAND `hw_id`s are enumerated
- **THEN** the command fails as `channel-attribution-ambiguous` and no description request is sent

#### Scenario: Firmware does not implement channel description

- **WHEN** the board answers `board.describe` with `unsupported-method`
- **THEN** the command fails as `channel-attribution-ambiguous`, explains that the firmware does not support channel description, and directs the user to upgrade the firmware

#### Scenario: Another answer is not a description

- **WHEN** the board answers the description request without a description and without `unsupported-method`
- **THEN** the command fails as `channel-attribution-ambiguous`, says the board description could not be obtained, and directs the user to check the connection or board state rather than presenting it as evidence of old firmware

### Requirement: A refused carrier is reported

When the bound board's description lists a refusal for a channel the resolved or
cached document declares, a command that needs that document SHALL fail as
`config-invalid` naming the document, the channel and the board's reason, with
guidance to correct the carrier or resource conflict, republish the corrected
package and restart the board. `channel ls` and `channel read` SHALL NOT fail:
they list the board's declared channels and say nothing about the refusal.

#### Scenario: A refused carrier blocks a download

- **WHEN** the board refused the package's carrier for `serial:4` and the selected download target names `serial:4`
- **THEN** the command fails as `config-invalid` naming the document, `serial:4` and the board's reason, and no programmer runs

#### Scenario: Listing is unaffected

- **WHEN** the board refused the package's carrier for `serial:4` and `hand channel ls` runs
- **THEN** the table lists the board's declared channels, `serial:4` is absent, and no warning is printed

#### Scenario: A post-restart refusal includes the next action

- **WHEN** setup confirmed the package, the board restarted, and a document-dependent command encounters a carrier the firmware refused
- **THEN** its existing `config-invalid` error names the refused channel and firmware reason and tells the user to correct the carrier or resource conflict, republish the corrected package and restart the board, without treating package publication as proof the carrier is usable
