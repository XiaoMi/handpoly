# Spec Delta

## Purpose

Define the firmware side of the HAND control link: how many received bytes it
buffers, what it does when that fills, and how outputs are ordered on the way
back to the host. The wire format itself (frames, methods, error codes) is owned
by the `hand` repository's `control-link` capability and is out of scope here.

## ADDED Requirements

### Requirement: Input buffering capacity
The control link SHALL buffer exactly 4096 received bytes that firmware code has
not yet consumed, so a host writing a 4096-byte frame is not truncated by the
transport. The buffer is bounded and the transport applies no flow control to
the host: bytes that do not fit are dropped, never held back by declining to
receive them.

#### Scenario: A 4096-byte write is buffered intact
- **WHEN** a host writes 4096 bytes to the control link and firmware code then reads
- **THEN** all 4096 bytes are returned, in the order received, with no byte dropped

#### Scenario: The buffer boundary is exact
- **WHEN** 4097 bytes arrive with nothing consumed in between
- **THEN** the first 4096 are retained and only the last byte is dropped

### Requirement: Input overflow accounting
Every received byte the input path cannot buffer SHALL be counted in an
input-drop counter, which only increases while the firmware runs and wraps at 32
bits. A discarded byte SHALL NOT go uncounted, and a buffered byte SHALL NOT be
counted as dropped.

#### Scenario: Overflow is counted, not silent
- **WHEN** 5000 bytes arrive with nothing consumed
- **THEN** 4096 bytes are readable and the input-drop counter has advanced by 904

#### Scenario: Retained bytes are not counted
- **WHEN** bytes are received into free buffer space and then read back
- **THEN** the input-drop counter does not change

### Requirement: Whole-output serialization
The control link SHALL emit outputs in order, and each output SHALL reach the
host as one contiguous run of bytes: bytes of one output SHALL NOT appear
between two fragments of another, and an output SHALL be completed before the
next one is begun. An output that cannot be queued SHALL be dropped as a whole.

#### Scenario: Slow host still sees whole outputs
- **WHEN** several outputs are emitted while the host reads nothing, and the host then reads to quiescence
- **THEN** the received byte stream equals the concatenation of the emitted outputs in emission order, with every output intact

#### Scenario: An output that does not fit is dropped whole
- **WHEN** an output is emitted that does not fit in the remaining output capacity
- **THEN** none of its bytes reach the host and the output-drop counter advances by one

#### Scenario: A partially written output is completed first
- **WHEN** the host frees output space after reading only part of the current output, and another output has been emitted meanwhile
- **THEN** the host receives the remainder of the current output before any byte of the later one

### Requirement: Output overflow accounting
Every output refused by the serializer SHALL be counted in an output-drop
counter, which only increases while the firmware runs and wraps at 32 bits. An
output that is queued and later delivered SHALL NOT be counted as dropped.

#### Scenario: Dropped outputs are counted
- **WHEN** the output capacity is exhausted and further outputs are emitted
- **THEN** the output-drop counter advances once per refused output and the delivered stream stays consistent

#### Scenario: Delivered outputs are not counted
- **WHEN** outputs are emitted and the host reads them all
- **THEN** the output-drop counter does not change

### Requirement: A detached port neither accumulates nor replays
A host is attached when the control CDC port is open — the port reports
connected only after a host has opened it. While no host is attached, the
control link SHALL discard buffered input and SHALL NOT queue output: an output
emitted while detached is dropped as a whole and counted. A host that attaches
later SHALL NOT receive anything produced before it attached.

#### Scenario: Detach discards buffered input
- **WHEN** bytes are buffered and the host detaches before reading them
- **THEN** a host that attaches afterwards reads none of those bytes

#### Scenario: Detach does not queue output
- **WHEN** outputs are emitted while no host is attached and a host then attaches
- **THEN** it receives none of those outputs and the output-drop counter has advanced for each of them
