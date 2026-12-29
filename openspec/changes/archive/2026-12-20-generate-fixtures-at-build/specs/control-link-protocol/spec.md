# Spec Delta

## MODIFIED Requirements

### Requirement: The canonical vectors are reproduced

The firmware's own encoder SHALL produce this repository's canonical control-link response vectors exactly, delimiters included — it sends no requests, so `ping.req.bin` and `stream-open.req.bin` are decoder fixtures — and its decoder SHALL accept the canonical request vectors and reject the negative vector as `malformed-frame`. Vectors SHALL be generated from `scripts/generate-control-link-fixtures.py` into the CMake build directory; no committed binary fixture or copy SHALL be kept.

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

## ADDED Requirements

### Requirement: Firmware vector checks are an explicit test target

The firmware build SHALL provide an explicit aggregate target `hand-test` that generates the control-link fixtures into the CMake build directory, then compiles and runs both existing host-side checkers (`ctl_proto_vector_check.c` and `ctl_proto_stream_vector_check.c`) against that directory. The normal `hand-fw` build SHALL NOT depend on `hand-test`, invoke Python, or generate fixture files.

#### Scenario: Normal firmware build generates no fixtures

- **WHEN** `cmake -S firmware -B build && cmake --build build -j` runs without Python or `hand-test`
- **THEN** only `hand-fw` is built, no fixture generator is invoked, no generated fixture file appears and the vector checkers are neither compiled nor run

#### Scenario: hand-test runs both checkers

- **WHEN** `cmake --build build --target hand-test` runs
- **THEN** the control-link fixtures are generated into the CMake build directory, and both host-side checkers compile and run against that generated directory

#### Scenario: Either checker fails the target

- **WHEN** either vector checker reports a mismatch against the generated directory
- **THEN** the `hand-test` target fails

#### Scenario: hand-fw does not depend on the test target

- **WHEN** the `hand-fw` target is built
- **THEN** `hand-fw` has no build dependency on `hand-test` or either vector checker
