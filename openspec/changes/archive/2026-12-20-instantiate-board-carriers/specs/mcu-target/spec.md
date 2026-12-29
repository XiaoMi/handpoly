# Spec Delta

## ADDED Requirements

### Requirement: A board applies the package's board-device carriers at boot

At boot the firmware SHALL read the channel section of the package its file store
holds, when one is published, and SHALL instantiate one channel per `board`-device
carrier the board can apply, appending each to its channel table for the life of
the boot. A carrier the board cannot apply SHALL be refused and reported as
`control-link`'s refusals requirement states. A carrier SHALL NOT be applied while
the board is running: the package takes effect at the next boot.

#### Scenario: A package with a board carrier

- **WHEN** a board boots with a published package whose channel section declares one `uart` peripheral carrier on free pins
- **THEN** the board's description declares that channel beside its build-time channels, and `refused` is empty

#### Scenario: No package

- **WHEN** a board boots with no published package
- **THEN** its description declares exactly its build-time channels

#### Scenario: A publish takes effect at the next boot

- **WHEN** a package declaring a board carrier is published to a running board
- **THEN** the board's description does not change until the board next boots, and the daemon's binding does not change until then

#### Scenario: A package without a channel section

- **WHEN** a board boots with a published package that carries no channel section, or a section that is malformed
- **THEN** the board declares its build-time channels alone, and a malformed section refuses every carrier it holds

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

- **WHEN** a carrier names `peripheral` `uart` on a board whose DUT serial channel uses UART0
- **THEN** the firmware instantiates the channel on UART1, and the DUT channel keeps UART0

#### Scenario: The peripheral takes the carrier's pins

- **WHEN** a carrier on the `pico2` board names `tx` `4` and `rx` `5`, pins the board reserves for nothing
- **THEN** bytes the host writes to the stream leave through pin `4` and bytes arriving on pin `5` reach the stream, at the settings the host last configured

#### Scenario: The debug lines keep their own driver

- **WHEN** a carrier's pins are applied and the DUT serial channel is in the `uart` function
- **THEN** the DUT channel's two lines are driven only by its own peripheral, and the carrier's peripheral drives only the carrier's pins

## REMOVED Requirements

### Requirement: The pico2 board declares one control-endpoint UART

**Reason**: a product document's `board` carrier now declares such a channel on pins it names, and the firmware allocates the instance at boot. With two PL011s and one taken by `swd:0`, a build-time entry would leave no instance for a carrier, so no board declares one.

**Migration**: the `pico2` table loses its `uart:0` entry; a carrier with `peripheral` `uart`, `tx` `4`, `rx` `5` declares the same lines as any free locator.
