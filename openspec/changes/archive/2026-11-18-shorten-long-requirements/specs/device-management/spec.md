## ADDED Requirements

### Requirement: The identity configuration directory

The identity configuration directory SHALL be `${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`,
and on Windows `%APPDATA%\hand\devices\` when neither `XDG_CONFIG_HOME` nor `HOME` names a
location.

#### Scenario: The directory follows the environment

- **WHEN** the identity configuration directory is resolved with `XDG_CONFIG_HOME` set
- **THEN** DUT files are read from `$XDG_CONFIG_HOME/hand/devices/`

## MODIFIED Requirements

### Requirement: Minimal identity configuration

Optional DUT identity configurations SHALL be JSON files in the identity configuration
directory, each declaring string fields `alias` and `hw_id`. `alias` SHALL be non-empty
and contain no ASCII whitespace. A file MAY also declare `plugin` and `channels`, which
discovery SHALL ignore. A missing directory SHALL mean no configured DUTs; invalid or
conflicting files SHALL fail as `config-invalid` and name the relevant file.

#### Scenario: Configuration declares an alias

- **WHEN** a configuration contains `{ "alias": "front-lock", "hw_id": "05B8FFD649769855" }`
- **THEN** discovery identifies that hardware ID as `front-lock`

#### Scenario: Configuration directory is absent

- **WHEN** the identity configuration directory does not exist
- **THEN** discovery proceeds with no configured DUTs instead of failing

#### Scenario: Hardware identity is claimed twice

- **WHEN** two configuration files claim the same `hw_id`, or two files declare the same `alias`
- **THEN** discovery fails as `config-invalid`, names the conflicting files, and emits no device list

#### Scenario: Installed binding is discovered

- **WHEN** a file written by `device setup` declares `alias`, `hw_id` and `plugin`
- **THEN** discovery reports that DUT under its alias and ignores the product-side member

#### Scenario: Plugin is unreachable

- **WHEN** a configured DUT references a plugin whose document cannot be read
- **THEN** discovery still reports that DUT instead of failing

#### Scenario: Configuration directory resolves on Windows

- **WHEN** discovery runs on Windows with neither `XDG_CONFIG_HOME` nor `HOME` set
- **THEN** it reads DUT files from `%APPDATA%\hand\devices\` and writes nothing when that directory is absent

### Requirement: `device setup` publishes the package, then writes the binding

Only when the host rules pass SHALL setup publish the built package at `/product/plugin.pkg`
through the daemon's control session for the board, as one request the daemon completes as a
write, a read-back and a comparison of the bytes in one turn. It SHALL write the board's
`<HW_ID>.json` in the identity configuration directory only when the daemon answers that the
bytes agree, and SHALL start a daemon lazily when none answers while opening no port itself.

#### Scenario: A plugin document is installed

- **WHEN** a valid plugin document and a 16-digit hardware ID are given, the configuration directory holds no conflicting alias, and that board has a control port
- **THEN** the package is published at `/product/plugin.pkg` and read back identical, `<HW_ID>.json` is created, the command exits `0`, and it reports the alias, the hardware ID, the written path, the published path and the size

#### Scenario: Board is unplugged and no daemon runs

- **WHEN** the board is absent, or no daemon is running and none can be started, and a valid plugin document and hardware ID are given
- **THEN** the command fails as `device-provision-failed` or with the lifecycle kind that names the daemon fault, nothing is published, and no file is written

#### Scenario: Running twice writes the same document

- **WHEN** setup runs again with the same plugin document and hardware ID
- **THEN** the same bytes are published and confirmed again, the file's bytes after the second run equal its bytes after the first, and the command exits `0`

#### Scenario: A binding is installed on Windows

- **WHEN** setup publishes successfully on Windows with neither `XDG_CONFIG_HOME` nor `HOME` set
- **THEN** the binding is created under `%APPDATA%\hand\devices\` and the reported path is that file
