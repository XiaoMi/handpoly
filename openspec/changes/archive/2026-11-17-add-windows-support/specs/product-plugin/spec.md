# Spec Delta

## MODIFIED Requirements

### Requirement: The local script is the one the board's configuration names

The script SHALL be taken from the local configuration that addresses the board: the `*.json` file in the identity configuration directory (`${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`, and on Windows `%APPDATA%\hand\devices\` when neither `XDG_CONFIG_HOME` nor `HOME` names a location) whose parsed identity declares that `hw_id`. Its `plugin` member SHALL resolve against that file's directory, and the document's `script` SHALL resolve against the document's directory, as the document rules already state.

#### Scenario: The local document decides

- **WHEN** the board's file names a document whose script prints `local`, and the board's package holds a different script
- **THEN** the call reports `source: local` and prints `local`

#### Scenario: A file that claims no board does not decide

- **WHEN** the directory holds DUT files for other boards beside the one addressing this board
- **THEN** only the file addressing this board chooses the script, and none of the others is executed

#### Scenario: The configuration directory resolves on Windows

- **WHEN** the call runs on Windows and neither `XDG_CONFIG_HOME` nor `HOME` is set
- **THEN** the local configuration is read from `%APPDATA%\hand\devices\`, and a directory holding no file for the board falls back to the board's package

### Requirement: A programmer that fails is reported with its status

A child that cannot be started SHALL fail as `config-invalid` naming the program. A
child that exits non-zero, or on Unix dies of a signal, SHALL fail as
`device-provision-failed` naming its status and including the kept last 2000 bytes of
each non-empty stream, and no post-hook SHALL run.

#### Scenario: A failing programmer is reported

- **WHEN** the programmer exits `1` after writing an error message
- **THEN** the command fails as `device-provision-failed` carrying the status and that
  message's tail

#### Scenario: A programmer that cannot start is a local fault

- **WHEN** the argv's program does not exist
- **THEN** the command fails as `config-invalid` naming the program and releases the
  lease

#### Scenario: A programmer is ended by the platform on Windows

- **WHEN** a programmer is ended by the platform on Windows, which reports an exit
  code and no signal
- **THEN** the command fails as `device-provision-failed` naming that code, without
  claiming a signal death
