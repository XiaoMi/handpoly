# Spec Delta

## MODIFIED Requirements

### Requirement: The board description method is dispatched

A request whose `method` is `board.describe` SHALL reach the board's description
handler and SHALL NOT be answered `unsupported-method`. The answer SHALL carry the
board's identifier, its channel declarations and its `refused` list, and SHALL be
produced without the second core.

#### Scenario: A description request reaches the handler

- **WHEN** a request names `board.describe` with no parameters
- **THEN** its answer is a result carrying `board`, `channels` and `refused`, not `unsupported-method`

#### Scenario: The answer does not wait for the second core

- **WHEN** the second core is not answering and a `board.describe` request arrives
- **THEN** the request is answered from the channel table the board built at boot, without waiting for the second core

#### Scenario: The answer includes refusals

- **WHEN** the board's package declares a carrier the board refused at boot
- **THEN** the answer's `refused` list carries that carrier and its reason, and `channels` does not declare it

### Requirement: The canonical vectors are reproduced

The firmware's own encoder SHALL produce the canonical response vectors of this
repository's `control-link` capability exactly, delimiters included — it
sends no requests, so `ping.req.bin` and `stream-open.req.bin` are decoder
fixtures on this side — and its decoder SHALL accept the canonical request vectors
and reject the negative vector as `malformed-frame`. Those files SHALL be read in
place from `openspec/fixtures/control-link/`; no copy or snapshot SHALL be kept.

#### Scenario: The response vector matches

- **WHEN** the firmware encodes a ping result from the pinned values, including an `uptime` past 2^32
- **THEN** its bytes equal `pong.res.bin`

#### Scenario: The board description vector matches

- **WHEN** the firmware encodes a board description from the pinned values, including its `refused` list
- **THEN** its bytes equal `describe.res.bin`

#### Scenario: The stream vectors match

- **WHEN** the firmware encodes the pinned `stream.open` answer and the pinned `stream.data` frame
- **THEN** their bytes equal `stream-open.res.bin` and `stream-data.bin`

#### Scenario: The error vector matches

- **WHEN** the firmware answers a `ping` whose `params` is text
- **THEN** its bytes equal `error.res.bin`

#### Scenario: The request vector decodes

- **WHEN** the firmware decodes `ping.req.bin`
- **THEN** it reads `id` 1, method `ping` and no `params`, and answers with the result for that id

#### Scenario: The board description request vector decodes

- **WHEN** the firmware decodes `describe.req.bin`
- **THEN** it reads `id` 1, method `board.describe` and no `params`, and answers with the description for that id

#### Scenario: The stream request vector decodes

- **WHEN** the firmware decodes `stream-open.req.bin`
- **THEN** it reads `id` 2, method `stream.open` and `stream` `0`, and answers with the result for that id

#### Scenario: The negative vector is rejected

- **WHEN** the firmware decodes `invalid-indefinite.bin`, whose payload uses an indefinite-length form
- **THEN** it reports `malformed-frame` instead of a request
