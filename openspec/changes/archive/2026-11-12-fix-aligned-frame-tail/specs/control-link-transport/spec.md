# Spec Delta

## ADDED Requirements

### Requirement: Arriving bytes are readable at once

Bytes SHALL become readable from the control link as soon as the bytes carrying them
arrive, wherever they fall in a frame, so no frame waits for more bytes that have not
come.

#### Scenario: A 64-byte frame is answered

- **WHEN** a host writes a 64-byte frame and waits without writing another byte
- **THEN** the frame is decoded and answered

#### Scenario: A 128-byte and a 192-byte frame are answered

- **WHEN** a host writes a 128-byte frame, and separately a 192-byte frame, each followed by no further byte
- **THEN** each frame is answered, and neither answer waits for a later byte

#### Scenario: A 63-, a 65- and a 127-byte frame are answered too

- **WHEN** a host writes a 63-, a 65- and a 127-byte frame, each followed by no further byte
- **THEN** each is answered, so the lengths that used to stall are not the only ones that work

#### Scenario: The longest frame is answered

- **WHEN** a host writes a 4608-byte frame and waits without writing another byte
- **THEN** it is answered, and the answer is not truncated
