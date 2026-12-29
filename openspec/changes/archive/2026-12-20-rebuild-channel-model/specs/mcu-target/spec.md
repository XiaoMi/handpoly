# Spec Delta

## MODIFIED Requirements

### Requirement: A board derives its baseline from the USB descriptor

Every board SHALL declare its channels in one channel table at build time. A
channel carried by a USB interface SHALL name that interface by the constant the
USB descriptor defines, and the build SHALL fail when the table contradicts that
descriptor. No second table of interface numbers or of channels SHALL be
maintained by hand, and the interface numbers SHALL be declared once in a header
that needs no SDK header of its own. `board.describe` SHALL be encoded by walking
the table, so the table is the single place a board states its channels.

#### Scenario: The self channel follows the descriptor

- **WHEN** a board is built whose USB descriptor names its DUT serial interface
- **THEN** the table's entry for that channel names that interface number, without a hand-written copy of the number

#### Scenario: A contradiction fails the build

- **WHEN** a board's table names a USB interface for a channel that the descriptor assigns to another function
- **THEN** the build fails with a compile-time error naming the conflicting constants

#### Scenario: The description is the table

- **WHEN** a board's `board.describe` answer is encoded
- **THEN** it carries one declaration per table entry, in table order, and no channel the table does not hold

### Requirement: A board's baseline names the devices soldered onto it

A board MAY declare USB devices that are part of the board and carry its channels.
Each such declaration SHALL name a non-zero vendor id and product id, and SHALL NOT
claim the board's own vendor and product id. A board with no such device SHALL
declare none. A device that is attached to a board rather than part of it is not
part of the table.

#### Scenario: The bridge board declares its bridge

- **WHEN** the `hand_rp2354b` board is built
- **THEN** its table declares the CH344 vendor and product id with one channel per bridge interface

#### Scenario: A board without a bridge declares none

- **WHEN** a board with no soldered USB bridge is built
- **THEN** its table declares no channel on an attached device

#### Scenario: A carrier may not impersonate the board

- **WHEN** a board's table declares a device whose vendor and product id equal the board's own
- **THEN** the build fails with a compile-time error
