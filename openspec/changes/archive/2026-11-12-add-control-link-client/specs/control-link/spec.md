# Spec Delta

## ADDED Requirements

### Requirement: Host session

A host SHALL keep at most one request outstanding on a link, allocate request `id`s from `1`
upward, and never reuse an `id` on that link, so an abandoned request's late answer cannot be taken
for a later request's answer. It SHALL match an answer by `id` alone, so an answer carries no
sequence number and no session state of its own. A request without arguments SHALL omit `params`,
because an absent `params` means no arguments.

#### Scenario: A request is answered by its own id

- **WHEN** a host sends the first request on a link and the board answers it
- **THEN** that answer carries `id` `1` and completes that request

#### Scenario: Ids rise across a session

- **WHEN** a host sends two requests in turn on one link
- **THEN** they carry `id` `1` and `id` `2`, and each answer completes the request whose `id` it repeats

#### Scenario: A request without arguments omits params

- **WHEN** a host pings a board with no arguments, at `id` `1`
- **THEN** its frame is byte for byte the pinned `ping.req.bin` vector, carrying no `params`

### Requirement: Exchange budget

A host SHALL give a request one second by default before giving up on it, SHALL report the miss to
its caller, and SHALL leave the link usable: the abandoned request is never completed later, and
the next request on the same link is exchanged normally.

#### Scenario: A silent board times out

- **WHEN** a board sends nothing within the budget
- **THEN** the caller sees a timeout for that request, and the link is not closed

#### Scenario: The link survives a timeout

- **WHEN** a request timed out and the next request on the same link is answered
- **THEN** that second request completes with its own answer

#### Scenario: The budget is one second by default

- **WHEN** a host opens a link and configures no budget
- **THEN** it waits one second before reporting a missing answer

### Requirement: Messages a client ignores

A payload that cannot be an answer to an outstanding request — a map with no `id`, an `id` of `0`,
or an `id` no request is waiting for — SHALL be discarded without closing the link, without an
answer, and without being reported as a failure of any request. A host SHALL count such frames.
Version 0 carries no event, so a map with `event` and `data` and no `id` is not a message this
version delivers, and is discarded the same way.

#### Scenario: An event-shaped frame is ignored

- **WHEN** a map carrying `event` and `data` and no `id` arrives while a request is outstanding
- **THEN** it is discarded, counted, and the outstanding request still completes with its own answer

#### Scenario: A late answer is discarded

- **WHEN** a board answers a request after the host gave up on it
- **THEN** the answer is discarded and counted, no failure is reported for it, and the next request is exchanged normally

#### Scenario: An answer with an unrelated id is discarded

- **WHEN** an answer carries an `id` no request is waiting for, including `id` `0`
- **THEN** it is discarded and counted, and the link stays usable

### Requirement: Client failures are distinguishable

A host SHALL surface the three wire error kinds as failures distinguishable without reading
`message`, and SHALL carry the board's `message` through unchanged. A payload outside the permitted
encoding subset SHALL fail as `malformed-frame`, the same kind every other frame fault produces, so
a caller never has to interpret a decoder's own vocabulary.

#### Scenario: The three kinds stay apart

- **WHEN** a board answers `unsupported-method`, `invalid-params` or `malformed-frame`
- **THEN** the caller receives three failures it can tell apart without reading the message text

#### Scenario: The board's message survives

- **WHEN** a board answers `invalid-params` with the message `params: expected a map`
- **THEN** the caller reads exactly that message

#### Scenario: A banned encoding is a malformed frame

- **WHEN** a payload uses an indefinite length, a tag, a float, a repeated key or bytes after its first item
- **THEN** the host fails that frame as `malformed-frame`
