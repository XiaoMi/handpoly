# Spec Delta

## ADDED Requirements

### Requirement: A call's exchange reserves the REPL channel

While a call's or a warm-up's REPL exchange runs for a board, the daemon SHALL
hold that board's `repl:0` as a daemon-internal reservation of that exchange
and refuse new user input on it: attachments keep their settled paused-input
notice, and `channel send` fails without queueing any delayed write. The
reservation ends when the exchange ends.

#### Scenario: Attachment input during an exchange

- **WHEN** an attached client sends input while a call's exchange runs on `repl:0`
- **THEN** the daemon writes nothing and sends `channel.inputRefused`, at most once for that exchange, and fresh input reaches the channel once the exchange has ended

#### Scenario: Send during an exchange

- **WHEN** `hand channel send repl:0 "print(1)"` runs while a warm-up's exchange runs on that channel
- **THEN** it fails as `channel-lent` naming the exchange in progress, queues no delayed write and performs no worker write

#### Scenario: Attach during an exchange

- **WHEN** a client attaches to `repl:0` while a call's exchange runs
- **THEN** the attach succeeds at once, delivers any requested replay, and receives the exchange's REPL output as it is captured

#### Scenario: The exchange is never blocked by an attachment

- **WHEN** a call starts while any number of clients are attached to `repl:0`, and one of them stops reading
- **THEN** the exchange runs within its budget, refusing new input while it lasts, and the slow attachment follows the existing delivery-bound rule

#### Scenario: The reservation is not a lease

- **WHEN** a call's exchange runs on `repl:0` while a client is attached
- **THEN** the attachment receives no `channel.lease` notification, `hand channel ls` still reports the channel `capturing`, and the reservation leaves no lease behind when the exchange ends

### Requirement: An entry for the REPL channel is refused

A product document's `channels` entry or alias naming `repl:0` SHALL fail that
document's validation as `config-invalid` naming the document and the channel,
whatever members the entry carries, judged before its members are judged
against the transport.

#### Scenario: A manifest entry for the REPL channel

- **WHEN** a board's cached manifest declares a `channels` entry for `repl:0`
- **THEN** the package fails validation as `config-invalid` naming the package and `repl:0`, the board binds with every channel at the built-in defaults, and a command that needs the document fails naming the package path

#### Scenario: Setup refuses an entry for the REPL channel

- **WHEN** `hand device setup --from` names a document whose `channels` declare `repl:0`
- **THEN** the setup fails as `config-invalid` naming the file and `repl:0`, nothing is published, and the device keeps its previously published package

#### Scenario: An alias for the REPL channel

- **WHEN** a document gives `repl:0` an alias
- **THEN** the document fails as `config-invalid` naming the document and `repl:0`, and the channel answers only under its canonical locator

#### Scenario: The REPL channel always opens at the defaults

- **WHEN** a board with a valid package binds
- **THEN** `repl:0` opens with the transport's built-in settings, and no `stream.configure` is sent for it at bind time or after

## MODIFIED Requirements

### Requirement: A description's declarations are validated

A locator SHALL be spelled as `control-link` defines and SHALL appear once. A `board`-device
endpoint's interface SHALL NOT be the board's control interface. An `attached`
endpoint's vendor and product id SHALL be non-zero and SHALL NOT be the board's own. An
`attached` endpoint for a device with more than one port SHALL name an interface. A serial
SHALL be printable ASCII. A declared transport SHALL be one this daemon implements. Two
declarations SHALL NOT name one control stream. The board identifier SHALL be non-empty
printable text.

#### Scenario: A malformed locator

- **WHEN** a board's description declares the channel `serial:00`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator, and no port is opened

#### Scenario: A self declaration names the control interface

- **WHEN** a board's description declares a `board`-device channel on the interface that carries its control link
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that declaration

#### Scenario: A carrier impersonates the board

- **WHEN** a board's description declares an `attached` channel whose vendor and product id are the board's own
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that declaration

#### Scenario: A locator of an unknown kind

- **WHEN** a board's description declares the channel `Serial:0`, a word outside the locator spelling
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator, and no port is opened

#### Scenario: A locator with an empty word

- **WHEN** a board's description declares the channel `:0`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator, and no port is opened

#### Scenario: A duplicated locator

- **WHEN** a board's description declares `serial:0` twice
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that locator

#### Scenario: A transport the daemon does not implement

- **WHEN** a board's description declares the transport `i2c`
- **THEN** attribution fails as `channel-attribution-ambiguous` naming that channel and transport, and no port or stream is opened

