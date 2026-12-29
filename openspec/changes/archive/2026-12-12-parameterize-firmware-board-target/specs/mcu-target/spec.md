# Spec Delta

## ADDED Requirements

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

- **WHEN** the firmware is configured with `-DPICO_BOARD=pico2` or an unknown
  board name
- **THEN** CMake configure fails with a diagnostic naming the invalid board and
  available repository targets, without falling back to pico-sdk's built-in
  boards directory

#### Scenario: Pad count mismatch fails to compile

- **WHEN** a target's board configuration declares a GPIO count that differs
  from `NUM_BANK0_GPIOS` produced by its SDK board header
- **THEN** compilation fails at the compile-time assertion in the port's pin
  layer

## MODIFIED Requirements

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
