## ADDED Requirements

### Requirement: State-reporting commands wait for open attempts in flight

A reconciliation answering `channel.list`/`channels`, or serving `channel.send`, SHALL
wait at most 300 ms for an open attempt in flight on the bound lifecycle to stop being in
flight - its `Opened` or failure applied - and SHALL return at that point or when the
bound expires. The wait SHALL precede those commands' own checks. A reconciliation that
finds no attempt in flight SHALL wait for nothing, and the bound SHALL bound what one
command waits.

#### Scenario: Cold start reports capture, not a race

- **WHEN** a board has just bound, a state-reporting reconciliation finds its first open attempts in flight, and every port opens before the bound
- **THEN** the command waits and reports `capturing` rows rather than `offline` ones

#### Scenario: An attempt in flight delays the answer

- **WHEN** a state-reporting command reconciles and finds an open attempt in flight, and nothing else fails first
- **THEN** its answer is produced after that attempt stops being in flight instead of before it

#### Scenario: A send pays the wait before its own checks

- **WHEN** `channel.send` reconciles while an open attempt is in flight, and its target is lent or unknown
- **THEN** it pays at most the bound before reporting `channel-lent` or `channel-not-found`

#### Scenario: An attempt that never answers

- **WHEN** an open attempt neither opens nor fails
- **THEN** the command returns within the bound with those channels `offline`

### Requirement: A failed open ends the wait with its detail

An open that fails SHALL end the wait at that failure: the command answers before the
bound, and the daemon's recorded detail for that channel - the detail its status rows
carry, which `channel.list` rows do not - SHALL stay that error's detail as before the
wait existed; `channel.send` keeps its own existing refusal detail. The wait SHALL NOT retry, mask a
reason, or hold channel state across an await.

#### Scenario: A failed open is reported at once

- **WHEN** an open returns an error while a state-reporting command waits
- **THEN** the command answers before the bound and the daemon's status-row detail for that channel is that error's detail

### Requirement: Answers without state and recovery paths skip the open-settle wait

Commands whose answer carries no channel state - `channel.read`, `channel.attach`,
`channel.lend` - a release's recovery reconciliation, and the background poll SHALL NOT
perform the open-settle wait; a lend SHALL still await the close acknowledgements its
acquisition requires. A reconciliation that dispatches no open and finds none in flight
SHALL add no wait. The states, `channel.list` members and error kinds SHALL remain unchanged.

#### Scenario: Steady state pays nothing

- **WHEN** a reconciliation dispatches no open and none is in flight
- **THEN** it adds no wait and opens nothing

#### Scenario: An answer without state skips the open-settle wait

- **WHEN** `channel.read`, `channel.attach` or `channel.lend` reconciles while an open attempt is in flight
- **THEN** it performs no open-settle wait, a lease conflict still reports `channel-lent` at once, and a lend still awaits its close acknowledgements

#### Scenario: Release recovery does not wait

- **WHEN** `channel.release` ends a lease and triggers its recovery reconciliation
- **THEN** the release answers without waiting for the recovery opens

#### Scenario: No state is added

- **WHEN** any command waits, or its wait expires
- **THEN** rows still carry only `capturing`, `offline` or `lent`, and no public member, method or error kind is added
