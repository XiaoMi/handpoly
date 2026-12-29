# Spec Delta

## ADDED Requirements

### Requirement: Channel throughput window

The daemon SHALL keep, per channel and per direction, a rolling window of the bytes that
channel moved, three seconds wide, divided into 30 buckets of 100 ms, so its memory stays
constant whatever the byte or event rate. The width SHALL be a constant of the daemon: no
flag, IPC parameter, configuration file or document setting SHALL change it.

#### Scenario: Memory stays constant

- **WHEN** a channel moves bytes at any rate, for any duration
- **THEN** its window keeps 30 buckets per direction and grows with neither the byte count nor the number of events

#### Scenario: No setting changes the width

- **WHEN** a flag, an IPC parameter, a configuration file or a product document names a window width
- **THEN** the window stays three seconds wide

### Requirement: The rate of a capturing channel

A `capturing` row SHALL report `tx_bytes_per_sec` and `rx_bytes_per_sec` as integers: the
floor of the bytes inside the window divided by the window's three-second width, in bytes
per second. The divisor SHALL be the window width alone; a rate SHALL NOT be scaled by how
long the port has been open.

#### Scenario: Bytes inside the window

- **WHEN** a capturing channel received N bytes and wrote M bytes inside the window
- **THEN** its row reports `rx_bytes_per_sec` as the floor of N divided by 3 and `tx_bytes_per_sec` as the floor of M divided by 3

#### Scenario: Bytes older than the window

- **WHEN** every byte a capturing channel moved is older than the window
- **THEN** both of its members are `0`

#### Scenario: A rate is not scaled by the port's age

- **WHEN** a channel has been capturing for an hour and moved N bytes inside the window
- **THEN** its rate is the floor of N divided by 3, not an average over the hour

### Requirement: A bucket at the trailing edge expires whole

A bucket SHALL count only while its start instant is at or after the answer's instant minus
the window width; a byte in an older bucket SHALL never count. A rate therefore omits up to
one bucket width of bytes still inside the window and never includes a byte older than the
window.

#### Scenario: The bucket at the edge counts

- **WHEN** a bucket's start instant is exactly the answer's instant minus the window width
- **THEN** the bytes of that bucket count

#### Scenario: The bucket before the edge does not

- **WHEN** a bucket's start instant is earlier than the answer's instant minus the window width
- **THEN** none of its bytes count, whatever instants those bytes were recorded at

### Requirement: Each byte counts at the instant its I/O boundary observed it

The instant a byte counts at SHALL be the instant its I/O boundary observed it - the
worker's read, the arrival of a control-link stream frame, the return of a successful write
- and SHALL travel with the event, so a later application of that event SHALL NOT move the
byte into or out of the window.

#### Scenario: A lagging application keeps the read's instant

- **WHEN** the daemon applies a read later than the instant the port returned its bytes
- **THEN** those bytes count at the read's instant

#### Scenario: A write counts when it returns

- **WHEN** a write to a capturing channel succeeds
- **THEN** its bytes count at the instant the write returned

### Requirement: Received bytes count once, at the capture boundary

Every byte a channel captures SHALL count towards `rx_bytes_per_sec` exactly once, at the
single point where captured bytes enter the channel, which serves serial ports and
control-link streams alike. Counting SHALL NOT depend on the capture ring: bytes the ring
has already evicted SHALL still count.

#### Scenario: A control-link stream counts like a port

- **WHEN** a control-link stream channel receives a frame
- **THEN** its bytes count towards that channel's `rx_bytes_per_sec` as a serial port's bytes do

#### Scenario: Evicted bytes still count

- **WHEN** a channel's capture ring has evicted bytes that arrived inside the window
- **THEN** those bytes still count towards that channel's rate

### Requirement: Written bytes count on success

A channel's `tx_bytes_per_sec` SHALL count every successful write exactly once, by the
count the write reports: the count a serial write returns, or the count the board accepts
for a control-link stream write, which may be smaller than the request. A `channel send`, an
attachment's input and a REPL exchange's write on `repl:0` all count, each at the instant
its write returned. A failed write SHALL count nothing. The line ending `channel send`
appends is on the wire and counts.

#### Scenario: A text write counts its line ending

- **WHEN** `channel send serial:0 "AT"` succeeds with the default line ending
- **THEN** three bytes count towards that channel's `tx_bytes_per_sec`

#### Scenario: A partial stream write counts what the board accepted

- **WHEN** the board accepts one byte of a three-byte write to a control-link stream channel
- **THEN** one byte counts towards that channel's `tx_bytes_per_sec` and the two unaccepted bytes do not

#### Scenario: A failed write counts nothing

- **WHEN** a write to a channel fails
- **THEN** no byte counts towards that channel's `tx_bytes_per_sec`

#### Scenario: A REPL exchange's write counts

- **WHEN** a REPL exchange writes on `repl:0` and the board accepts N bytes
- **THEN** N bytes count towards `repl:0`'s `tx_bytes_per_sec`

#### Scenario: A write counts once, into the session that wrote it

- **WHEN** a `channel send`, an attachment's input or a REPL exchange's write succeeds on a capturing channel
- **THEN** the count it reported is added once to that channel's `tx_bytes_per_sec`, and a write that returns after its channel stopped capturing or started a new open attempt adds nothing

### Requirement: A rate never spans two port sessions

The window SHALL be cleared whenever a channel stops being `capturing` - a close, a lend,
an offline transition or a replaced binding - and whenever a new open attempt starts on a
channel that never left `capturing`, so a channel that starts capturing again counts from
zero. A rate SHALL NOT mix two port sessions and SHALL NOT span an interval the daemon did
not observe.

#### Scenario: A channel that captures again counts from zero

- **WHEN** a channel stops capturing and later starts capturing again
- **THEN** the bytes of its earlier session no longer count towards its rate

#### Scenario: A lent interval is not observed

- **WHEN** a channel is lent and later recovers its port
- **THEN** the rate it reports after recovery counts only the bytes of the recovered session

#### Scenario: A stream channel that reopens in place

- **WHEN** a control-link stream channel that never left `capturing` starts a new open attempt
- **THEN** its window is empty when that attempt starts, and its rate counts only the bytes captured since

#### Scenario: Frames between a failed open and the next attempt

- **WHEN** an open attempt on a channel fails and frames arrive before the next attempt starts
- **THEN** those frames count towards no rate of that channel

### Requirement: Rows without a rate

A `lent` or `offline` row SHALL report no rate: both JSON members SHALL be `null` and the
table SHALL print `N/A` in the `TX` and `RX` columns, because the daemon observed nothing of
a port it does not hold.

#### Scenario: A lent row reports no rate

- **WHEN** `hand channel ls` lists a lent channel
- **THEN** its row prints `N/A` in both columns and carries both members as `null` in JSON

#### Scenario: An offline row reports no rate

- **WHEN** `hand channel ls` lists an offline channel
- **THEN** its row prints `N/A` in both columns and carries both members as `null` in JSON

### Requirement: The rate members are optional on the wire

`tx_bytes_per_sec` and `rx_bytes_per_sec` SHALL be optional members of a `channel.list`
row. A row that carries neither SHALL read as absent, SHALL render as `N/A` in both table
columns and `null` in JSON, and the command SHALL still exit `0`.

#### Scenario: A row without the members

- **WHEN** `channel.list` answers a row that carries neither member
- **THEN** `hand channel ls` prints `N/A` in both columns, `--json` prints both members as `null`, and the command exits `0`

#### Scenario: A row that carries both members

- **WHEN** `channel.list` answers a row that carries both members
- **THEN** the CLI renders those values unchanged

### Requirement: The table prints rates with binary units

The `TX` and `RX` columns SHALL print a rate human readably, in `B/s`, `KiB/s` or `MiB/s`
according to its magnitude, and SHALL print `N/A` where the row carries no rate.

#### Scenario: A rate prints with its unit

- **WHEN** a capturing row reports a rate
- **THEN** its `TX` and `RX` cells print the number with the `B/s`, `KiB/s` or `MiB/s` unit that fits it

### Requirement: Throughput is the same on every host

The window and the rates it yields SHALL behave identically on Windows and on Linux/macOS,
with no platform-specific path.

#### Scenario: The same bytes give the same rate

- **WHEN** the same bytes move inside the same window on Windows and on Linux/macOS
- **THEN** both hosts report the same rates

## MODIFIED Requirements

### Requirement: Channel listing

When a board is bound, `hand channel ls [--device <DEVICE>] [--json]` SHALL report one row
per channel declared for the bound board, in locator order, with `dut`, `channel`, `alias`,
`transport`, `state`, `tx_bytes_per_sec` and `rx_bytes_per_sec`. The table headers SHALL be
`DUT`, `CHANNEL`, `ALIAS`, `TRANSPORT`, `STATE`, `TX`, and `RX`.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object whose sole member is a `channels` array, aliases use `null` when
  absent, each row's `transport` is its declared transport, each row carries `tx_bytes_per_sec`
  and `rx_bytes_per_sec`, and rows run in locator order over the board's declared channels

#### Scenario: Lent listing

- **WHEN** a channel is lent and no discovery or attribution failure blocks listing
- **THEN** its existing `state` field is `lent`, it reports no throughput, and no lease, holder, token, or port field is added

#### Scenario: Nothing has been bound

- **WHEN** no HAND board is online and no earlier binding exists
- **THEN** the list is empty, human output says no channels were found, JSON is `{"channels":[]}`, and the command exits `0`

#### Scenario: A board with fewer channels

- **WHEN** the bound board declares only `swd:0`
- **THEN** the listing carries one row for `swd:0` and no row for any `serial:N` channel

### Requirement: Answers without state and recovery paths skip the open-settle wait

Commands whose answer carries no channel state - `channel.read`, `channel.attach`,
`channel.lend` - a release's recovery reconciliation, and the background poll SHALL NOT
perform the open-settle wait; a lend SHALL still await the close acknowledgements its
acquisition requires. A reconciliation that dispatches no open and finds none in flight
SHALL add no wait. The states and error kinds SHALL remain unchanged; `channel.list` gains
only the two throughput rates.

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
- **THEN** rows still carry only `capturing`, `offline` or `lent`, no public method or error kind is added, and the only members `channel.list` gains are `tx_bytes_per_sec` and `rx_bytes_per_sec`
