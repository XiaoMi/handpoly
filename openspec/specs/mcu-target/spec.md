# mcu-target Specification

## Purpose
Pin the MCU variant, package and boot flash the firmware is built for:
RP2354B (RP2350 family, QFN-80, 48 GPIO pads, 2 MB stacked flash), with the
board definition owned by this repository, so build-target drift is a spec
violation rather than a silent assumption.

## Requirements

### Requirement: Target board selection is owned by this repository

Each firmware build SHALL select one RP2350-family target board via `PICO_BOARD`
(defaulting to `hand_rp2354b`) from repository-owned directories under
`firmware/boards/<board>/`. Configure SHALL fail when `PICO_BOARD` does not
match a complete in-repo target and SHALL NOT fall back to a pico-sdk built-in
board. A compile-time check SHALL verify the compiled pad count matches the
board's declared GPIO count.

#### Scenario: Default build selects hand_rp2354b

- **WHEN** the firmware is configured from a clean build directory without
  passing `-DPICO_BOARD=...`
- **THEN** CMake selects `hand_rp2354b` and resolves its headers from
  `firmware/boards/hand_rp2354b/`

#### Scenario: Stock SDK board is rejected at configure time

- **WHEN** the firmware is configured with `-DPICO_BOARD=pico` (a pico-sdk
  built-in board that is not a repository target) or an unknown board name
- **THEN** CMake configure fails with a diagnostic naming the invalid board and
  available repository targets, without falling back to pico-sdk's built-in
  boards directory

#### Scenario: Pad count mismatch fails to compile

- **WHEN** a target's board configuration declares a GPIO count that differs
  from `NUM_BANK0_GPIOS` produced by its SDK board header
- **THEN** compilation fails at the compile-time assertion in the port's pin
  layer

### Requirement: The firmware is built for the RP2354B

For the `hand_rp2354b` target, the firmware SHALL be compiled for the RP2354B
(RP2350 family, QFN-80 package): the build SHALL select the B-package variant
(`PICO_RP2350A` 0, 48 bank-0 pads) and SHALL NOT inherit a pico-sdk board
definition for its chip facts. The board definition SHALL be owned by this
repository under `firmware/boards/hand_rp2354b/`.

#### Scenario: The build compiles for the B package

- **WHEN** the firmware image is configured and built for `hand_rp2354b` from a
  clean build directory
- **THEN** the build compiles with `PICO_RP2350A` 0, so `NUM_BANK0_GPIOS` is
  48, and a compile-time assertion in the port's pin layer pins that count to
  the board configuration

#### Scenario: The board header is this repository's

- **WHEN** the build resolves the board header for `hand_rp2354b`
- **THEN** it resolves to `firmware/boards/hand_rp2354b/hand_rp2354b.h` (found
  through the build's board-header search path), not to a board header inside
  the pico-sdk

#### Scenario: Pads above 29 respond

- **WHEN** a script on the `hand_rp2354b` device constructs
  `machine.Pin(32, Pin.OUT)` and drives it, or the `hand` module's pin seam
  drives a pad in 30–47 (including paired writes on pads 32–47)
- **THEN** the pad's level follows and no parameter-range panic or 32-bit mask
  truncation occurs

### Requirement: The stacked flash is the boot device

The firmware SHALL boot from the RP2354B's in-package 2 MB flash: the
boot-stage-2 code SHALL configure the stacked flash die, and the flashing
paths the repository documents SHALL work against the RP2354B — including
resetting the running firmware into BOOTSEL and booting the new image.

#### Scenario: Cold boot from the stacked flash

- **WHEN** a board carrying the built image is powered on
- **THEN** the image executes from the in-package 2 MB flash and the firmware
  starts normally

#### Scenario: Reflash through the running firmware boots the new image

- **WHEN** a board running this firmware is reflashed over USB, which resets it
  into BOOTSEL
- **THEN** the new image is written and boots, as on the previous chip
  variant

### Requirement: Built firmware artifacts are board-qualified

Every firmware build for target `<board>` SHALL emit board-qualified output
filenames (`hand-fw-<board>.uf2` and `hand-fw-<board>.elf`), and embed
`<board>` and the firmware version in RP2350 binary info readable by
`picotool info`.

#### Scenario: Output filenames name the target board

- **WHEN** the firmware is configured and built for `hand_rp2354b`
- **THEN** the build produces `hand-fw-hand_rp2354b.elf` and
  `hand-fw-hand_rp2354b.uf2`

#### Scenario: Binary info embeds the target board and version

- **WHEN** the built `hand-fw-<board>.uf2` or `hand-fw-<board>.elf` is
  inspected (for example with `picotool info -a`)
- **THEN** the binary info reports the program name `hand-fw-<board>`, the
  configured `PICO_BOARD` value `<board>`, and `HAND_FW_VERSION`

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

### Requirement: The channel table is the single source of the description

No second table of interface numbers or of channels SHALL be maintained by hand, and the
interface numbers SHALL be declared once in a header that needs no SDK header of its own.
`board.describe` SHALL be encoded by walking the table, so the table is the single place a
board states its channels.

#### Scenario: The table is maintained in one place

- **WHEN** a channel or its USB interface number changes on a board
- **THEN** the one channel table and the header that declares the interface numbers are the only places edited, and no second hand-maintained table exists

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

### Requirement: The board identifier is one value

The identifier a board reports as its model SHALL be the same value its REPL
reports and the same value its description carries, so that every surface
names the board identically.

#### Scenario: The identifier agrees across surfaces

- **WHEN** a board is built
- **THEN** the identifier its description carries, the identifier its REPL prints and the identifier compiled into its binary info are one value

### Requirement: The firmware is built for the RP2350A

For the `pico2` target, the firmware SHALL be compiled for the RP2350A (RP2350
family, QFN-60 package): the build SHALL select the A-package variant
(`PICO_RP2350A` 1, 30 bank-0 pads) and SHALL NOT inherit a pico-sdk board
definition for its chip facts — the board definition SHALL be owned by this
repository under `firmware/boards/pico2/`, replicating the chip facts of the
pico-sdk `pico2` board (RP2350A, external QSPI flash, 4 MB).

#### Scenario: The build compiles for the A package

- **WHEN** the firmware image is configured and built for `pico2` from a clean
  build directory
- **THEN** the build compiles with `PICO_RP2350A` 1, so `NUM_BANK0_GPIOS` is
  30, and a compile-time assertion in the port's pin layer pins that count to
  the board configuration

#### Scenario: The board header is this repository's

- **WHEN** the build resolves the board header for `pico2`
- **THEN** it resolves to `firmware/boards/pico2/pico2.h` (found through the
  build's board-header search path), not to a board header inside the pico-sdk

#### Scenario: Pads above 29 do not exist

- **WHEN** a script on the `pico2` device constructs `machine.Pin(30, Pin.OUT)`
- **THEN** the id is refused as a pad that does not exist on this chip

### Requirement: The external QSPI flash is the boot device

For the `pico2` target, the firmware SHALL boot from the board's external 4 MB
QSPI flash (W25Q080): the boot-stage-2 code SHALL configure the QSPI flash, and
the flashing paths the repository documents SHALL work against the `pico2` —
including resetting the running firmware into BOOTSEL and booting the new
image.

#### Scenario: Cold boot from the QSPI flash

- **WHEN** a `pico2` board carrying the built image is powered on
- **THEN** the image executes from the external 4 MB flash and the firmware
  starts normally

#### Scenario: Reflash through the running firmware boots the new image

- **WHEN** a `pico2` board running this firmware is reflashed over USB, which
  resets it into BOOTSEL
- **THEN** the new image is written and boots, as on the other board variant

### Requirement: A control-endpoint UART channel is driven by the board

A channel the board's table declares with transport `uart` and a `control`
endpoint SHALL be driven by one `uart` peripheral instance on the pins the entry
names, SHALL take a stream number no other entry uses, and SHALL NOT add a USB
interface to the board's descriptor. Its bytes SHALL cross the control link as
`control-link`'s stream frames define, and its settings SHALL be applied through
`stream.configure`.

#### Scenario: The channel has no USB interface

- **WHEN** a board's table carries a `uart` channel with a `control` endpoint
- **THEN** the USB descriptor is unchanged, and the entry's declaration carries an endpoint of `type` `control` with a `stream` number no other entry uses

#### Scenario: The debug lines keep their own driver

- **WHEN** a control-endpoint UART channel is open and the DUT serial channel is in the `uart` function
- **THEN** the DUT channel's two lines are driven only by its own peripheral, and the other channel's peripheral drives only the pins its entry names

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
