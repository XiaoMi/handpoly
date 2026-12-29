# Spec Delta

## ADDED Requirements

### Requirement: `device provision` uploads a plugin package

`hand device provision --from <FILE> --device <HW_ID> [--json]` SHALL validate the template and plugin with the same rules as `device setup`, build the product plugin package, open the control port projected for `<HW_ID>`, upload the package to `/product/plugin.pkg` with `fs.put`, read it back with `fs.get`, and compare the bytes. It SHALL write no host configuration, start no daemon, and report one object with `dut`, `hw_id`, `path` and integer `size`.

#### Scenario: A valid template is provisioned

- **WHEN** a valid template and hardware ID are given and that board has a control port
- **THEN** the command uploads `/product/plugin.pkg`, reads the same bytes back, exits `0`, and reports the alias, hardware ID, path and size

#### Scenario: The binding is not installed

- **WHEN** `device provision` succeeds
- **THEN** the configuration directory keeps exactly the files it had, because `device setup` owns the binding

#### Scenario: No daemon is started

- **WHEN** `device provision` runs
- **THEN** it opens the control port directly and no daemon endpoint is created

#### Scenario: Default output

- **WHEN** the same provision runs without `--json`
- **THEN** stdout carries the alias, hardware ID, path and size as readable text, not JSON

### Requirement: Provisioning failures are distinguishable

A template or plugin fault SHALL fail as `config-invalid`; a missing control port, failed open or exchange, refused put or byte mismatch SHALL fail as `device-provision-failed`; a USB enumeration failure SHALL remain `device-discovery-failed`. A board-facing failure SHALL leave stdout empty and name the board and `/product/plugin.pkg`.

#### Scenario: The board does not enumerate

- **WHEN** no control port projects for the given hardware ID
- **THEN** the command fails as `device-provision-failed` and names the hardware ID

#### Scenario: The board refuses the package

- **WHEN** the board answers the put with an error
- **THEN** the command fails as `device-provision-failed`, carries the board's message, and reports no success

#### Scenario: The read-back differs

- **WHEN** the bytes read back with `fs.get` differ from the built package
- **THEN** the command fails as `device-provision-failed` and names the path

#### Scenario: The template is broken

- **WHEN** the template does not parse or its plugin does not resolve
- **THEN** the command fails as `config-invalid` before opening any port
