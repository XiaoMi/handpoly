# flash-layout Specification

## Purpose
Fix where firmware code may live in flash and which flash region belongs to
stored data, so a growing image can never overwrite data that has to survive a
reflash.

## Requirements

### Requirement: Flash size matches the chip

The firmware SHALL be built for the configured target board's flash size
(`FLASH_SIZE`, 2 MB on `hand_rp2354b`): the linker's flash region, the
`PICO_FLASH_SIZE_BYTES` that flash operations are compiled against, and the
board configuration's flash size SHALL all equal the target board header's
declared flash size. A mismatch between the SDK flash size and the board
configuration SHALL fail to compile.

#### Scenario: The link region is the chip

- **WHEN** the firmware is configured and linked for a target board (such as
  `hand_rp2354b` with 2 MB flash)
- **THEN** the linker's flash region spans `0x10000000` through
  `0x10000000 + FLASH_SIZE - 1` (`0x10000000`–`0x101FFFFF` on `hand_rp2354b`)
  and the build reports the image against `FLASH_SIZE`, not against a larger
  size

#### Scenario: The bounds check is compiled against the chip

- **WHEN** the firmware image is built for a target board
- **THEN** the `PICO_FLASH_SIZE_BYTES` that `hardware_flash`'s bounds check is
  compiled with equals the target board's `FLASH_SIZE` (2 MB on
  `hand_rp2354b`), and a compile-time assertion confirms agreement with the
  board configuration so no caller can issue an offset at or beyond the chip's
  end

### Requirement: The image ends below the data region

The firmware SHALL reserve the 64 KB immediately below the top 4 KB sector —
offsets `[FLASH_SIZE - 68 KB, FLASH_SIZE - 4 KB)` (XIP ceiling
`0x10000000 + FLASH_SIZE - 68 KB`; `0x001EF000`–`0x001FEFFF` / `0x101EF000` on
2 MB `hand_rp2354b`) — for data storage, and no image byte SHALL be placed at
or above the data region's XIP start address.

#### Scenario: An image that fits links

- **WHEN** the firmware is built and its image ends at or below
  `0x10000000 + FLASH_SIZE - 68 KB` (`0x101EF000` on `hand_rp2354b`)
- **THEN** linking succeeds, and the 64 KB data region above it is left free
  of image bytes

#### Scenario: An image that would reach the reservation fails

- **WHEN** a build would end above `0x10000000 + FLASH_SIZE - 68 KB` while
  still fitting inside the flash region
- **THEN** linking fails, and the diagnostic names the reserved region

### Requirement: The last 4 KB sector holds no stored data

The firmware SHALL NOT place image bytes or stored data in the top 4 KB sector
`[FLASH_SIZE - 4 KB, FLASH_SIZE)` (`0x001FF000`–`0x001FFFFF` on 2 MB
`hand_rp2354b`): the RP2350-E10 erratum workaround writes that sector, through
a BOOTSEL drag-and-drop of the UF2 and not through a `picotool` load.

#### Scenario: The erratum workaround may erase that sector

- **WHEN** a board is reflashed by a path that performs the erratum workaround
- **THEN** the erase it performs covers `[FLASH_SIZE - 4 KB, FLASH_SIZE)`
  (`0x001FF000`–`0x001FFFFF` on `hand_rp2354b`) and no byte of the data region

### Requirement: Reflashing leaves the data region untouched

Neither path this repository documents SHALL write any byte of the reserved
64 KB data region `[FLASH_SIZE - 68 KB, FLASH_SIZE - 4 KB)`: flashing the built
image with `picotool` SHALL write only the flash the image occupies, and a
BOOTSEL drag-and-drop of the same image SHALL write nothing above the image
except `[FLASH_SIZE - 4 KB, FLASH_SIZE)`, the erratum sector above the data
region.

#### Scenario: Reflash stays out of the data region

- **WHEN** the built image is written to a board with `picotool`
- **THEN** every address it writes is below `0x10000000 + FLASH_SIZE - 68 KB`
  (`0x101EF000` on `hand_rp2354b`), so stored data remains as it was

#### Scenario: Drag-and-drop stays out of the data region

- **WHEN** the built image is copied to a board in BOOTSEL mode as a file
- **THEN** the only write above the image is the erratum record at
  `0x10FFFF00`, which lands in `[FLASH_SIZE - 4 KB, FLASH_SIZE)` and not in the
  data region, so stored data remains as it was

### Requirement: The firmware writes nothing into the data region

Firmware code SHALL NOT erase or program flash at or above offset
`FLASH_SIZE - 68 KB`, except through the file store, which SHALL write only
`[FLASH_SIZE - 68 KB, FLASH_SIZE - 4 KB)` and SHALL issue every erase and
program from core 0.

#### Scenario: No firmware write path reaches the region

- **WHEN** the firmware boots, serves the REPL, runs DAP sessions and takes its
  diagnostics sample
- **THEN** no erase or program it issues in any of those activities targets
  offset `FLASH_SIZE - 68 KB` or above

#### Scenario: Only core 0 writes flash

- **WHEN** a host puts and removes files while core 1 runs MicroPython
- **THEN** every erase and program came from core 0's io task through the
  store, the image's only `flash_range_erase` and `flash_range_program` call
  sites are in the store's flash layer, and no code that runs on core 1 issues
  an erase or a program

#### Scenario: The store writes the region and nothing else

- **WHEN** a host puts and removes files over the control link
- **THEN** every erase and program the firmware issues is at or above
  `FLASH_SIZE - 68 KB` and below `FLASH_SIZE - 4 KB` (`0x001EF000`–`0x001FEFFF`
  on `hand_rp2354b`)

#### Scenario: No write leaves the region upward

- **WHEN** the largest transfer this firmware accepts fills every data sector
- **THEN** no byte at or above `FLASH_SIZE - 4 KB` (`0x001FF000` on
  `hand_rp2354b`) is erased or programmed, so the erratum sector and the image
  region are never touched

#### Scenario: Reflashing still leaves stored files alone

- **WHEN** the built image is written with `picotool` after a board has stored
  files
- **THEN** every address written is below `0x10000000 + FLASH_SIZE - 68 KB`
  (`0x101EF000` on `hand_rp2354b`), and the files read back unchanged
