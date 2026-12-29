# Spec Delta

## ADDED Requirements

### Requirement: The board declares the REPL as a control stream

Each board's channel table SHALL declare the channel `repl:0` with transport
`uart` and a `control` endpoint naming stream `0`, and no other entry of the
table SHALL name stream `0`. The board SHALL NOT expose a REPL USB interface:
the REPL's bytes travel the control link as that table entry's stream, and the
description the firmware answers carries the declaration beside the board's
other channels.

#### Scenario: The description declares the REPL channel

- **WHEN** a host asks a board built from either target for its description
- **THEN** the answer's `channels` carries `repl:0` of transport `uart` with an endpoint of `type` `control` and `stream` `0`, and no other declaration names stream `0`

#### Scenario: No REPL USB interface enumerates

- **WHEN** a host enumerates the board's USB interfaces
- **THEN** none of them is a REPL CDC interface, and the REPL is reachable only through the control link's `repl:0` stream

### Requirement: The REPL stream moves the VM's bytes

The `repl:0` stream's source SHALL be the bytes the MicroPython runtime prints
and its sink the bytes the runtime reads: while the stream is open, printed
bytes are buffered in the stream's own fixed buffer and emitted as `stream.data`
frames in order, and the data of `stream.write` frames reaches the runtime's
input in the order the frames arrived. The runtime SHALL keep running whatever
the host does with the stream.

#### Scenario: Printed bytes flow out

- **WHEN** the runtime prints its boot banner while the stream is open
- **THEN** the bytes reach the host as one or more `stream.data` frames for stream `0`, in print order

#### Scenario: Written bytes flow in

- **WHEN** a host sends `stream.write` frames of data to stream `0` while the runtime reads
- **THEN** the runtime reads those bytes in the order the frames carried them

### Requirement: The REPL stream's settings are accepted and have no effect

A `stream.configure` for the `repl:0` stream SHALL run the same member, type and
value checks as any `uart` stream, SHALL be answered with the normal empty
result, and SHALL change nothing, because the REPL has no line coding to apply.
A `stream.open` for it SHALL answer `transport` `uart` and `frames` `bytes` like
any byte stream.

#### Scenario: Settings are accepted and change nothing

- **WHEN** a host sends `stream.configure` for stream `0` whose members are the transport's and in range
- **THEN** the answer is the normal empty result and the REPL is unaffected

#### Scenario: A member out of range is still refused

- **WHEN** a host sends `stream.configure` for stream `0` whose `data_bits` is `9`
- **THEN** the answer is `invalid-params` naming `data_bits`, exactly as for any other stream

### Requirement: A closed or unattended REPL stream drops output

While the `repl:0` stream is closed, or no host is attached to the control link,
the bytes the runtime prints SHALL be dropped behind a bounded amount of
staging, SHALL NOT be counted or reported, and SHALL NOT be replayed: a stream
opened later delivers only what the runtime prints from that moment.

#### Scenario: Output while closed is not replayed

- **WHEN** the runtime prints while the stream is closed and a host opens the stream afterwards
- **THEN** the host receives none of those bytes, and the frames that follow carry only later output

#### Scenario: The REPL keeps running with no host

- **WHEN** no host is attached to the control link and the runtime soft-resets and prints its banner
- **THEN** the bytes are dropped and the runtime continues at its prompt
