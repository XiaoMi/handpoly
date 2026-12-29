# Spec Delta

## Purpose

Fix where firmware code may live in flash and which flash region belongs to
stored data, so a growing image can never overwrite data that has to survive a
reflash.

## ADDED Requirements

### Requirement: Flash size matches the chip

The firmware SHALL be built for a 2 MB flash: the linker's flash region and the
size the flash operations it can issue are compiled against SHALL both be 2 MB.

#### Scenario: The link region is the chip

- **WHEN** the firmware is configured and linked
- **THEN** the linker's flash region spans `0x10000000`–`0x101FFFFF` and the
  build reports the image against 2 MB, not against a larger size

#### Scenario: The bounds check is compiled against the chip

- **WHEN** the firmware image is built
- **THEN** the `PICO_FLASH_SIZE_BYTES` that `hardware_flash`'s bounds check is
  compiled with is 2 MB, so the first caller cannot issue an offset at or beyond
  the chip's end

### Requirement: The image ends below the data region

The firmware SHALL reserve `0x001EF000`–`0x001FEFFF` (`0x101EF000`–
`0x101FEFFF`), 64 KB, for data storage, and no image byte SHALL be placed at or
above `0x101EF000`.

#### Scenario: An image that fits links

- **WHEN** the firmware is built and its image ends at or below `0x101EF000`
- **THEN** linking succeeds, and the 64 KB above it is left free of image bytes

#### Scenario: An image that would reach the reservation fails

- **WHEN** a build would end above `0x101EF000` while still fitting inside the
  flash region
- **THEN** linking fails, and the diagnostic names the reserved region

### Requirement: The last 4 KB sector holds no stored data

The firmware SHALL NOT place image bytes or stored data in
`0x001FF000`–`0x001FFFFF`: the RP2350-E10 erratum workaround writes that sector,
through a BOOTSEL drag-and-drop of the UF2 and not through `tools/flash.sh`.

#### Scenario: The erratum workaround may erase that sector

- **WHEN** a board is reflashed by a path that performs the erratum workaround
- **THEN** the erase it performs covers `0x001FF000`–`0x001FFFFF` and no byte of
  the data region

### Requirement: Reflashing leaves the data region untouched

Neither path this repository documents SHALL write any byte of
`0x001EF000`–`0x001FEFFF`: flashing the built image with `tools/flash.sh` SHALL
write only the flash the image occupies, and a BOOTSEL drag-and-drop of the same
image SHALL write nothing above the image except `0x001FF000`–`0x001FFFFF`, the
erratum sector above the data region.

#### Scenario: Reflash stays out of the data region

- **WHEN** the built image is written to a board with `tools/flash.sh`
- **THEN** every address it writes is below `0x101EF000`, so stored data remains
  as it was

#### Scenario: Drag-and-drop stays out of the data region

- **WHEN** the built image is copied to a board in BOOTSEL mode as a file
- **THEN** the only write above the image is the erratum record at
  `0x10FFFF00`, which lands in `0x001FF000`–`0x001FFFFF` and not in the data
  region, so stored data remains as it was

### Requirement: The firmware writes nothing into the data region

Firmware code SHALL NOT erase or program flash at or above offset `0x001EF000`.

#### Scenario: No firmware write path reaches the region

- **WHEN** the firmware boots, serves the REPL, runs DAP sessions and takes its
  diagnostics sample
- **THEN** no erase or program it can issue targets offset `0x001EF000` or above
