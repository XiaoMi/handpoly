# Spec Delta

## MODIFIED Requirements

### Requirement: Input buffering capacity
The control link SHALL buffer exactly 4608 received bytes that firmware code has
not yet consumed, so a host writing a 4608-byte frame is not truncated by the
transport. The buffer is bounded and the transport applies no flow control to
the host: bytes that do not fit are dropped, never held back by declining to
receive them.

#### Scenario: A 4096-byte write is buffered intact
- **WHEN** a host writes 4096 bytes to the control link and firmware code then reads
- **THEN** all 4096 bytes are returned, in the order received, with no byte dropped

#### Scenario: A 4608-byte write is buffered intact
- **WHEN** a host writes 4608 bytes to the control link and firmware code then reads
- **THEN** all 4608 bytes are returned, in the order received, with no byte dropped

#### Scenario: The buffer boundary is exact
- **WHEN** 4609 bytes arrive with nothing consumed in between
- **THEN** the first 4608 are retained and only the last byte is dropped

### Requirement: Input overflow accounting
Every received byte the input path cannot buffer SHALL be counted in an
input-drop counter, which only increases while the firmware runs and wraps at 32
bits. A discarded byte SHALL NOT go uncounted, and a buffered byte SHALL NOT be
counted as dropped.

#### Scenario: Overflow is counted, not silent
- **WHEN** 5000 bytes arrive with nothing consumed
- **THEN** 4608 bytes are readable and the input-drop counter has advanced by 392

#### Scenario: Retained bytes are not counted
- **WHEN** bytes are received into free buffer space and then read back
- **THEN** the input-drop counter does not change

### Requirement: Whole-output serialization
The control link SHALL emit outputs in order, and each output SHALL reach the
host as one contiguous run of bytes: bytes of one output SHALL NOT appear
between two fragments of another, and an output SHALL be completed before the
next one is begun. An output that cannot be queued SHALL be dropped as a whole,
and the output arena SHALL hold one frame of the wire format's maximum size, so
a maximum-size answer is never refused for want of room.

#### Scenario: Slow host still sees whole outputs
- **WHEN** several outputs are emitted while the host reads nothing, and the host then reads to quiescence
- **THEN** the received byte stream equals the concatenation of the emitted outputs in emission order, with every output intact

#### Scenario: An output that does not fit is dropped whole
- **WHEN** an output is emitted that does not fit in the remaining output capacity
- **THEN** none of its bytes reach the host and the output-drop counter advances by one

#### Scenario: A partially written output is completed first
- **WHEN** the host frees output space after reading only part of the current output, and another output has been emitted meanwhile
- **THEN** the host receives the remainder of the current output before any byte of the later one

#### Scenario: One maximum frame is queued whole
- **WHEN** the arena is empty and the firmware emits an answer that is one 4608-byte frame
- **THEN** the whole frame is queued and the host receives it with no byte missing
