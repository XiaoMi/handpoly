# Spec Delta

## Purpose

Gives callers a stable way to discover configured and implicit DUTs by each board's unique hardware identity, without requiring product plugins or a board control-link exchange.

## ADDED Requirements

### Requirement: Stable device identity

Every device reported by `hand device list` SHALL contain exactly `dut`, `hw_id`, `online` and `configured`. `hw_id` SHALL be the board's unique 16-uppercase-hex-digit USB serial; `online` SHALL describe board enumeration, not physical DUT presence.

#### Scenario: JSON device shape

- **WHEN** `hand device list --json` reports a device
- **THEN** its entry has exactly the string fields `dut` and `hw_id` and boolean fields `online` and `configured`

#### Scenario: Physical DUT is absent

- **WHEN** a board enumerates but no physical DUT is attached to it
- **THEN** the board is still reported online and no physical-presence field is invented

### Requirement: Minimal identity configuration

Optional DUT identity configurations SHALL be JSON files in `${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`, each declaring string fields `alias` and `hw_id`. `alias` SHALL be non-empty and contain no ASCII whitespace. A missing directory SHALL mean no configured DUTs; invalid or conflicting files SHALL fail as `config-invalid` and name the relevant file.

#### Scenario: Configuration declares an alias

- **WHEN** a configuration contains `{ "alias": "front-lock", "hw_id": "05B8FFD649769855" }`
- **THEN** discovery identifies that hardware ID as `front-lock`

#### Scenario: Configuration directory is absent

- **WHEN** the identity configuration directory does not exist
- **THEN** discovery proceeds with no configured DUTs instead of failing

#### Scenario: Hardware identity is claimed twice

- **WHEN** two configuration files claim the same `hw_id`, or two files declare the same `alias`
- **THEN** discovery fails as `config-invalid`, names the conflicting files, and emits no device list

### Requirement: Configured and implicit discovery

Discovery SHALL include configured DUTs whether online or offline, plus online boards not claimed by configuration. A configured DUT uses its alias as `dut`; an unconfigured board forms an implicit DUT with `dut` equal to `hw_id` and `configured` false.

#### Scenario: Unconfigured board is connected

- **WHEN** board `05B8FFD649769855` enumerates and no configuration claims it
- **THEN** the list contains `{ "dut": "05B8FFD649769855", "hw_id": "05B8FFD649769855", "online": true, "configured": false }`

#### Scenario: Configured board is offline

- **WHEN** configuration aliases `05B8FFD649769855` as `bench-lock` but that board does not enumerate
- **THEN** the list contains `bench-lock` with `online` false and `configured` true

#### Scenario: Configured online board is not duplicated

- **WHEN** a board's REPL and control interfaces enumerate and a configuration claims its hardware ID
- **THEN** one online configured entry reconciles the alias and hardware identity, with no implicit or per-interface duplicates

### Requirement: Deterministic discovery results

`hand device list` SHALL sort entries by `dut`, then `hw_id`. Its default output SHALL be a table with `DUT`, `HW_ID`, `ONLINE` and `SOURCE`; JSON output SHALL be one object with a `devices` array. An empty successful result SHALL exit `0`.

#### Scenario: No devices are available

- **WHEN** no configured DUTs or enumerated unconfigured boards exist
- **THEN** JSON output is `{"devices":[]}`, the default output says no devices were found, and the command exits `0`

#### Scenario: Results are reordered by the host

- **WHEN** the operating system returns the same boards in a different enumeration order
- **THEN** output remains sorted by `dut` and then `hw_id`, using `configured`/`implicit` for `SOURCE` and `yes`/`no` for `ONLINE`

### Requirement: Discovery is independent of board control

`hand device list` SHALL obtain its fields from configuration and USB metadata without opening a board control link. A configuration or USB enumeration failure SHALL produce no partial stdout; enumeration failure SHALL be `device-discovery-failed`.

#### Scenario: Control link cannot be opened

- **WHEN** a board's control interface enumerates but another process has opened its serial device
- **THEN** discovery still reports the board from its USB metadata

#### Scenario: USB enumeration fails

- **WHEN** the host cannot complete USB serial metadata enumeration
- **THEN** the command exits non-zero as `device-discovery-failed` and emits no partial device list

### Requirement: Device discovery IPC

The daemon SHALL expose `device.list` without parameters and SHALL reload configuration and USB metadata for each request. Its successful result SHALL use the same `{"devices":[...]}` shape as CLI JSON output.

#### Scenario: Discovery follows a hotplug

- **WHEN** an unconfigured board enumerates after an earlier `device.list` request
- **THEN** the next request includes its online implicit DUT without requiring a daemon restart

#### Scenario: Discovery follows a configuration change

- **WHEN** a valid identity configuration is added after an earlier `device.list` request
- **THEN** the next request reconciles the matching board under its configured alias
