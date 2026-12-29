# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
