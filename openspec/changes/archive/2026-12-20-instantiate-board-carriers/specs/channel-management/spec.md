# Spec Delta

## MODIFIED Requirements

### Requirement: DUT serial channel settings

A channel SHALL take the serial settings, the alias and the ring capacity of any other channel from the product document. A document whose entry declares a member its channel's transport does not define, or a flow control other than `none` for a UART the firmware drives, SHALL fail validation as `config-invalid` naming the document and the member. A UART the firmware drives is one whose endpoint is `control`, or `usb` on the `board` device: it is an instance of the firmware's `uart` peripheral, which has no handshake lines.

#### Scenario: Flow control is refused in a product document

- **WHEN** a product document's entry for `swd:0` declares `flow_control` `software` or `hardware`
- **THEN** the document fails validation as `config-invalid` naming the document and flow control

#### Scenario: Flow control is accepted on a bridge UART

- **WHEN** a product document's entry for `serial:0`, whose endpoint is `usb` on the `attached` CH344 device, declares `flow_control` `hardware`
- **THEN** the document validates and the setting is applied through the OS port, as before this change

#### Scenario: Flow control is refused on a board carrier

- **WHEN** a product document declares a `board` carrier for `serial:4` and its `channels` entry for `serial:4` declares `flow_control` `hardware`
- **THEN** the document fails validation as `config-invalid` naming the document, `serial:4` and flow control, without a board attached

#### Scenario: Invalid cached package falls back to built-in defaults

- **WHEN** the cached manifest's `swd:0` entry declares `flow_control` `software`
- **THEN** the package fails validation, the board binds with the built-in defaults, and a document-dependent command fails as `config-invalid` naming the package path

#### Scenario: Product default applies

- **WHEN** the cached manifest declares 921600 baud for `swd:0`
- **THEN** `swd:0` opens at bind time at 921600 with its other fields at their built-in defaults

#### Scenario: Other settings apply unchanged

- **WHEN** the resolved document's `swd:0` entry declares 7 data bits, even parity and 2 stop bits
- **THEN** `swd:0` opens with those values

### Requirement: The product document may overlay carriers

The daemon SHALL merge the `attached`-device entries of the bound board's cached manifest's
`carriers` member over the board's description, and SHALL recompute the result for every
binding attempt. An entry for a channel the board does not declare SHALL add that channel
as a `usb` declaration with an `attached` endpoint carrying a vendor id, a product id and
an interface number. The daemon SHALL NOT merge a `board`-device entry: the board applies
those itself, and the daemon learns the result only from the description. A board that
publishes no valid package SHALL have no overlay.

#### Scenario: An overlay adds a carrier

- **WHEN** a board's description declares no `attached`-device channel and its cached manifest declares one for `serial:0`
- **THEN** `serial:0` is bound to the declared device when exactly one enumerated port carries it

#### Scenario: A board without a package has no overlay

- **WHEN** a board publishes no package, or a package that failed validation
- **THEN** the channels declared for it are its description's

#### Scenario: A board-device carrier is the board's to apply

- **WHEN** a board's cached manifest declares a `board`-device carrier for `serial:4`
- **THEN** the daemon adds no channel from that entry and binds `serial:4` only when the board's description declares it

### Requirement: An overlay cannot change the baseline

An overlay entry for a channel the board's description already declares SHALL add only a
serial number. An entry SHALL NOT change the vendor id, product id or interface number of
a declaration the board makes, SHALL NOT remove a declaration and SHALL NOT declare a
`board`-device channel. An entry that breaks one of these rules SHALL fail as
`config-invalid` naming the document.

#### Scenario: An overlay adds a serial number

- **WHEN** a board's description declares `serial:0` on a bridge interface without a serial and its cached manifest declares a serial for `serial:0`
- **THEN** the device whose reported serial equals the declared serial after ASCII upper-casing is the one that binds

#### Scenario: An overlay cannot re-point a baseline channel

- **WHEN** the cached manifest declares a vendor id, product id or interface number for `serial:0` that differs from the description's
- **THEN** the command fails as `config-invalid` naming the document

#### Scenario: An overlay cannot declare the board's own interface

- **WHEN** the cached manifest's carriers declare, as an `attached` entry, a channel the board's description declares on its own device
- **THEN** the command fails as `config-invalid` naming the document

## ADDED Requirements

### Requirement: A refused carrier is reported

When the bound board's description lists a refusal for a channel the resolved or cached
document declares, a command that needs that document SHALL fail as `config-invalid`
naming the document, the channel and the board's reason. `channel ls` and `channel read`
SHALL NOT fail: they list the board's declared channels and say nothing about the refusal.

#### Scenario: A refused carrier blocks a download

- **WHEN** the board refused the package's carrier for `serial:4` and the selected download target names `serial:4`
- **THEN** the command fails as `config-invalid` naming the document, `serial:4` and the board's reason, and no programmer runs

#### Scenario: Listing is unaffected

- **WHEN** the board refused the package's carrier for `serial:4` and `hand channel ls` runs
- **THEN** the table lists the board's declared channels, `serial:4` is absent, and no warning is printed

### Requirement: A board carrier's settings are judged at load

A product document whose `carriers` declare a `board` peripheral for a channel
SHALL have that channel's `channels` entry judged at load, against the transport
the peripheral speaks: an entry declaring a member that transport does not
define, or a flow control other than `none` for a `uart` peripheral, SHALL fail
as `config-invalid` naming the document, the channel and the member, without a
board attached.

#### Scenario: A UART member on a non-UART entry

- **WHEN** a document's `carriers` declare a channel of a peripheral speaking `i2c` and its `channels` entry declares `baud_rate`
- **THEN** the document fails as `config-invalid` naming the document, the channel and the peripheral, because this firmware instantiates no such peripheral; the member is never judged

#### Scenario: Flow control on a board UART

- **WHEN** a document declares a `board` carrier with `peripheral` `uart` for `serial:4` and its `channels` entry for `serial:4` declares `flow_control` `hardware`
- **THEN** the document fails as `config-invalid` naming the document, `serial:4` and flow control, without a board attached
