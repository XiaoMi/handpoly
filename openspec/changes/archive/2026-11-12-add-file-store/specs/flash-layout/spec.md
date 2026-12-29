# Spec Delta

## MODIFIED Requirements

### Requirement: The firmware writes nothing into the data region

Firmware code SHALL NOT erase or program flash at or above offset `0x001EF000`,
except through the file store, which SHALL write only `0x001EF000`–`0x001FEFFF` and
SHALL issue every erase and program from core 0.

#### Scenario: No firmware write path reaches the region

- **WHEN** the firmware boots, serves the REPL, runs DAP sessions and takes its
  diagnostics sample
- **THEN** no erase or program it issues in any of those activities targets offset
  `0x001EF000` or above

#### Scenario: Only core 0 writes flash

- **WHEN** a host puts and removes files while core 1 runs MicroPython
- **THEN** every erase and program came from core 0's io task through the store, the
  image's only `flash_range_erase` and `flash_range_program` call sites are in the
  store's flash layer, and no code that runs on core 1 issues an erase or a program

#### Scenario: The store writes the region and nothing else

- **WHEN** a host puts and removes files over the control link
- **THEN** every erase and program the firmware issues is at or above
  `0x001EF000` and below `0x001FF000`

#### Scenario: No write leaves the region upward

- **WHEN** the largest transfer this firmware accepts fills every data sector
- **THEN** no byte at or above `0x001FF000` is erased or programmed, so the
  erratum sector and the image region are never touched

#### Scenario: Reflashing still leaves stored files alone

- **WHEN** the built image is written with `tools/flash.sh` after a board has
  stored files
- **THEN** every address written is below `0x101EF000`, and the files read back
  unchanged
