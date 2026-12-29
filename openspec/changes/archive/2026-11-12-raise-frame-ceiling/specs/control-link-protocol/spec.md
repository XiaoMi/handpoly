# Spec Delta

## MODIFIED Requirements

### Requirement: Oversize frames are discarded

A frame of at most 4608 bytes, delimiters included, SHALL be accepted; one that
would exceed that limit SHALL be discarded up to and including its next
delimiter, and SHALL be answered once with `malformed-frame` carrying `id` 0. No
part of it SHALL be decoded as a request, and the discard SHALL NOT be repeated
per discarded fragment.

#### Scenario: A frame at the limit
- **WHEN** a frame of exactly 4608 bytes, delimiters included, arrives
- **THEN** it is decoded as a request and not reported as malformed

#### Scenario: A frame over the limit
- **WHEN** a frame of 4609 or more bytes, delimiters included, arrives
- **THEN** the firmware answers once with `malformed-frame` and `id` 0, and decodes nothing from those bytes

#### Scenario: A frame at the limit is not a malformed frame
- **WHEN** a well-formed 4608-byte frame names a method this firmware does not implement
- **THEN** the answer is `unsupported-method`, which proves the frame was accepted and decoded

#### Scenario: An oversize frame arrives in pieces
- **WHEN** an oversize frame is delivered over several reads
- **THEN** exactly one `malformed-frame` is written for it

#### Scenario: The next frame is unaffected
- **WHEN** an oversize frame is followed by a well-formed request
- **THEN** that request is answered normally
