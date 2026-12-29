# mcu-target Delta

## ADDED Requirements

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

## REMOVED Requirements

### Requirement: Built firmware artifacts carry their target board identity

Every firmware build for target `<board>` SHALL emit board-qualified output
filenames (`hand-fw-<board>.uf2` and `hand-fw-<board>.elf`), embed `<board>`
and the firmware version in RP2350 binary info readable by `picotool info`,
and require `HAND_BOARD_ID` and `hand_board.board_id` to equal `<board>`.

#### Scenario: Output filenames name the target board

- **WHEN** the firmware is configured and built for `hand_rp2354b`
- **THEN** the build produces `hand-fw-hand_rp2354b.elf` and
  `hand-fw-hand_rp2354b.uf2`

#### Scenario: Binary info embeds the target board and version

- **WHEN** the built `hand-fw-<board>.uf2` or `hand-fw-<board>.elf` is
  inspected (for example with `picotool info -a`)
- **THEN** the binary info reports the program name `hand-fw-<board>`, the
  configured `PICO_BOARD` value `<board>`, and `HAND_FW_VERSION`

#### Scenario: Board directory and HAND_BOARD_ID mismatch fails contract check

- **WHEN** a board directory `firmware/boards/<dir>/` declares a
  `HAND_BOARD_ID` or `hand_board.board_id` different from `<dir>`
- **THEN** `firmware/tests/run_board_contract.sh` fails naming the mismatch
