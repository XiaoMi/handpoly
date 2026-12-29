# Spec Delta

## ADDED Requirements

### Requirement: A board declares its optional second serial function once
A board SHALL opt into a second board serial CDC function with one declaration
in its configuration, and the interface number that function takes SHALL be
declared once in the header that declares the interface numbers, shared by the
USB descriptor and the board's channel table. The interface count and the
compiled CDC instance count SHALL derive from the declaration; a board that does
not declare it SHALL keep six interfaces numbered 0 through 5 and two CDC
instances.

#### Scenario: A board that declares the function
- **WHEN** the `pico2` board is built
- **THEN** its configuration descriptor carries the second CDC at the interface the header declares, its interface count is eight, and three CDC instances are compiled

#### Scenario: A board that does not declare the function
- **WHEN** the `hand_rp2354b` board is built
- **THEN** its configuration descriptor carries six interfaces numbered 0 through 5 and two CDC instances are compiled

#### Scenario: No second list of interface numbers
- **WHEN** the second serial function's interface number changes
- **THEN** the header constant and the board's declaration are the only places edited, and no second hand-maintained table of interface numbers exists

### Requirement: A board's second serial channel drives its own peripheral
A board that declares the optional second serial function SHALL have that
channel driven by the `uart` peripheral instance and the pins its table entry
names, SHALL serve it whenever the firmware runs, SHALL NOT share an instance or
a pin with another channel the board declares, and SHALL mark its instance used,
so no package carrier takes it. The debug-line DUT serial channel is not this
channel.

#### Scenario: The channel's own peripheral
- **WHEN** the `pico2` board is built and its table declares `serial:0` on its own interface 6
- **THEN** that channel is driven by the `uart` instance and pins its entry names, and the DUT serial channel keeps its own instance and its own pins

#### Scenario: The instance is taken
- **WHEN** a board declares the second serial function on one `uart` instance and the DUT serial channel on the other, and a package declares a `board`-device `uart` carrier
- **THEN** the carrier is refused with a reason naming the peripheral and that no instance is free, and the board declares exactly its build-time channels

#### Scenario: A pin the channel drives is reserved
- **WHEN** a board's table declares a second serial channel whose entry names pin `4` as `tx`
- **THEN** the board reserves pin `4`, `machine.Pin` refuses it, and a carrier naming it is refused with a reason naming the pin and its reservation

## MODIFIED Requirements

### Requirement: A board derives its baseline from the USB descriptor

Every board SHALL declare its channels in one channel table at build time. A
channel carried by a USB interface SHALL name that interface by the constant the
USB descriptor defines, and the build SHALL fail when the table contradicts that
descriptor.

#### Scenario: The self channel follows the descriptor

- **WHEN** a board is built whose USB descriptor names its DUT serial interface
- **THEN** the table's entry for that channel names that interface number, without a hand-written copy of the number

#### Scenario: A second serial channel follows the descriptor

- **WHEN** a board is built whose USB descriptor declares a board serial CDC interface beside the DUT serial interface
- **THEN** the table's entry for that channel names that interface by the descriptor's constant, without a hand-written copy of the number

#### Scenario: A contradiction fails the build

- **WHEN** a board's table names a USB interface for a channel that the descriptor assigns to another function
- **THEN** the build fails with a compile-time error naming the conflicting constants

### Requirement: A carrier is refused when its pins or peripheral are unavailable

The firmware SHALL refuse a `board`-device carrier whose pin does not exist on the
board, whose pin the board reserves for a rail, a mux, a debug line or another
board function, whose pin another carrier of the same package takes, whose
peripheral type it cannot instantiate, or for which no peripheral instance is
free. A refusal SHALL name the pin, the peripheral or the reservation at
fault, and SHALL NOT instantiate the carrier or disturb any channel the board
already declares.

#### Scenario: A reserved pin

- **WHEN** a carrier names the board's SWCLK pin as `tx`
- **THEN** the carrier is refused with a reason naming the pin and its reservation, and the DUT serial channel is unchanged

#### Scenario: A nonexistent pin

- **WHEN** a carrier on the 30-pad board names pin `30`
- **THEN** the carrier is refused with a reason naming the pin as no GPIO on this board

#### Scenario: No instance is free

- **WHEN** a package's carriers declare two `uart` peripherals on a board with one UART no build-time channel uses
- **THEN** the first is applied, the second is refused with a reason naming the peripheral and that no instance is free, and `swd:0` stays declared

#### Scenario: Every instance is taken

- **WHEN** a package's carriers declare `uart` peripherals on a board whose build-time channels already use every `uart` instance
- **THEN** every such carrier is refused with a reason naming the peripheral and that no instance is free, and the board's declared channels are unchanged

#### Scenario: A pin a build-time channel drives

- **WHEN** a carrier names a pin a build-time channel's entry drives
- **THEN** the carrier is refused with a reason naming the pin and its reservation, and that channel is unchanged

#### Scenario: Two carriers share a pin

- **WHEN** two carriers of one package name the same pin
- **THEN** the later one in the section is refused with a reason naming the pin and the other carrier, and the earlier one is applied

#### Scenario: An unknown peripheral

- **WHEN** a carrier names a peripheral the firmware does not instantiate
- **THEN** the carrier is refused with a reason naming the peripheral

### Requirement: A carrier's UART takes a free instance and stream

A channel the firmware instantiates from a `board`-device carrier SHALL take
the first `uart` instance no build-time channel uses, SHALL take the next free
stream number, and SHALL NOT add a USB interface to the board's descriptor. It
is a control-endpoint UART channel as `A control-endpoint UART channel is driven
by the board` defines, with the carrier's pins as its entry's pins.

#### Scenario: The carrier's channel has no USB interface

- **WHEN** a board applies a `uart` peripheral carrier
- **THEN** the USB descriptor is unchanged, and the channel's declaration carries an endpoint of `type` `control` with a `stream` number no build-time channel uses

#### Scenario: The firmware allocates the instance

- **WHEN** a carrier names `peripheral` `uart` on a board whose build-time channels use UART0 alone
- **THEN** the firmware instantiates the channel on UART1, and the DUT channel keeps UART0

#### Scenario: A board with no free instance applies no carrier

- **WHEN** a board's build-time channels use both `uart` instances and a package declares a `board`-device `uart` carrier
- **THEN** the board instantiates no channel for it, adds no USB interface, and declares exactly its build-time channels

#### Scenario: The peripheral takes the carrier's pins

- **WHEN** a carrier on the `hand_rp2354b` board names `tx` `28` and `rx` `29`, pins the board reserves for nothing
- **THEN** bytes the host writes to the stream leave through pin `28` and bytes arriving on pin `29` reach the stream, at the settings the host last configured

#### Scenario: The debug lines keep their own driver

- **WHEN** a carrier's pins are applied and the DUT serial channel is in the `uart` function
- **THEN** the DUT channel's two lines are driven only by its own peripheral, and the carrier's peripheral drives only the carrier's pins
