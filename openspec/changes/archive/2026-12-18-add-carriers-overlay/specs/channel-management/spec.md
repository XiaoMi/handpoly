# Spec Delta

## ADDED Requirements

### Requirement: The product document may overlay carriers

The daemon SHALL merge the `carriers` member of the bound board's cached manifest over the
board's baseline, and SHALL recompute the result for every binding attempt. The channels
declared for a board SHALL then be its baseline overlaid by that member. An entry for a
channel the baseline does not declare SHALL add that channel as a `usb` declaration
carrying a vendor id, a product id and an interface number. A board that publishes no
valid package SHALL have no overlay.

#### Scenario: An overlay adds a carrier

- **WHEN** a board's baseline declares no `usb` channel and its cached manifest declares one for `serial:0`
- **THEN** `serial:0` is bound to the declared device when exactly one enumerated port carries it

#### Scenario: A board without a package has no overlay

- **WHEN** a board publishes no package, or a package that failed validation
- **THEN** the channels declared for it are its baseline's

### Requirement: An overlay cannot change the baseline

An overlay entry for a channel the baseline already declares SHALL add only a serial
number. An entry SHALL NOT change the vendor id, product id or interface number of a
baseline declaration, SHALL NOT remove a baseline declaration and SHALL NOT declare a
`self` channel. An entry that breaks one of these rules SHALL fail as `config-invalid`
naming the document.

#### Scenario: An overlay adds a serial number

- **WHEN** a board's baseline declares `serial:0` on a bridge interface without a serial and its cached manifest declares a serial for `serial:0`
- **THEN** the device whose reported serial equals the declared serial after ASCII upper-casing is the one that binds

#### Scenario: An overlay cannot re-point a baseline channel

- **WHEN** the cached manifest declares a vendor id, product id or interface number for `serial:0` that differs from the baseline's
- **THEN** the command fails as `config-invalid` naming the document

#### Scenario: An overlay cannot declare the board's own interface

- **WHEN** the cached manifest's carriers declare, as a `usb` entry, a channel the board's baseline declares `self`
- **THEN** the command fails as `config-invalid` naming the document

### Requirement: A published overlay takes effect on the next binding attempt

A `device.provision` whose read-back agrees SHALL replace the board's cached package, and
the next binding attempt SHALL use the `carriers` of the replaced package. The daemon SHALL
NOT require a restart, a replug or a new session for an overlay to take effect.

#### Scenario: Publishing an overlay re-binds

- **WHEN** a package whose manifest declares a carrier for a channel the bound board's baseline lacks is published and its read-back agrees
- **THEN** the next binding attempt binds that channel to the declared device

#### Scenario: Removing an overlay restores the baseline

- **WHEN** a package whose manifest declares no carrier is published to a board that was bound through an overlay
- **THEN** the next binding attempt binds the baseline's channels only
