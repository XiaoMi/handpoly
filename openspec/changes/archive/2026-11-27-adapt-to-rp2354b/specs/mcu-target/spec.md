# Spec Delta

## Purpose

Pin the MCU variant, package and boot flash the firmware is built for:
RP2354B (RP2350 family, QFN-80, 48 GPIO pads, 2 MB stacked flash), with the
board definition owned by this repository, so build-target drift is a spec
violation rather than a silent assumption.

## ADDED Requirements

### Requirement: The firmware is built for the RP2354B

The firmware SHALL be compiled for the RP2354B (RP2350 family, QFN-80
package): the build SHALL select the B-package variant (`PICO_RP2350A` 0,
48 bank-0 pads) and SHALL NOT inherit a pico-sdk board definition for its
chip facts. The board header SHALL be owned by this repository.

#### Scenario: The build compiles for the B package

- **WHEN** the firmware image is configured and built from a clean build
  directory
- **THEN** the build compiles with `PICO_RP2350A` 0, so `NUM_BANK0_GPIOS` is
  48, and a compile-time assertion in the port's pin layer pins that count

#### Scenario: The board header is this repository's

- **WHEN** the build resolves the board header for the configured board
- **THEN** it resolves to the repository's own board header (found through
  the build's board-header search path), not to a board header inside the
  pico-sdk

#### Scenario: Pads above 29 respond

- **WHEN** a script on the device constructs `machine.Pin(32, Pin.OUT)` and
  drives it, or the `hand` module's pin seam drives a pad in 30–47
- **THEN** the pad's level follows and no parameter-range panic occurs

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

- **WHEN** a board running this firmware is reflashed with
  `tools/flash.sh`, which resets it into BOOTSEL over USB
- **THEN** the new image is written and boots, as on the previous chip
  variant
