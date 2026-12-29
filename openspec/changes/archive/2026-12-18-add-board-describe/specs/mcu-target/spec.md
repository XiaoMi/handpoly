# Spec Delta

## ADDED Requirements

### Requirement: A board derives its baseline from the USB descriptor

Every board SHALL declare its channel baseline at build time from the interface
constants its USB descriptor defines, through one description header, and the build
SHALL fail when the declared baseline contradicts that descriptor. No third table of
interface numbers SHALL be maintained by hand, and the interface numbers SHALL be
declared once in a header that needs no SDK header of its own.

#### Scenario: The self channel follows the descriptor

- **WHEN** a board is built whose USB descriptor names its DUT serial interface
- **THEN** the board's baseline declares that interface number for its self channel, without a hand-written copy of the number

#### Scenario: A contradiction fails the build

- **WHEN** a board's baseline declares a self interface that its USB descriptor assigns to another function
- **THEN** the build fails with a compile-time error naming the conflicting constants

### Requirement: A board's baseline names the devices soldered onto it

A board MAY declare USB devices that are part of the board and carry its channels.
Each such declaration SHALL name a non-zero vendor id and product id, and SHALL NOT
claim the board's own vendor and product id. A board with no such device SHALL
declare none. A device that is attached to a board rather than part of it is not
part of the baseline.

#### Scenario: The bridge board declares its bridge

- **WHEN** the `hand_rp2354b` board is built
- **THEN** its baseline declares the CH344 vendor and product id with one channel per bridge interface

#### Scenario: A board without a bridge declares none

- **WHEN** a board with no soldered USB bridge is built
- **THEN** its baseline declares no `usb` channel

#### Scenario: A carrier may not impersonate the board

- **WHEN** a board's baseline declares a device whose vendor and product id equal the board's own
- **THEN** the build fails with a compile-time error

### Requirement: The board identifier is one value

The identifier a board reports as its model SHALL be the same value its REPL
reports and the same value its description carries, so that every surface
names the board identically.

#### Scenario: The identifier agrees across surfaces

- **WHEN** a board is built
- **THEN** the identifier its description carries, the identifier its REPL prints and the identifier compiled into its binary info are one value
