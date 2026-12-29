## MODIFIED Requirements

### Requirement: The local script is the one the board's configuration names

The script SHALL be taken from the local configuration that addresses the board: the `*.json`
file in the identity configuration directory whose parsed identity declares that `hw_id`. Its
`plugin` member SHALL resolve against that file's directory, and the document's `script` SHALL
resolve against the document's directory, as the document rules already state.

#### Scenario: The local document decides

- **WHEN** the board's file names a document whose script prints `local`, and the board's package holds a different script
- **THEN** the call reports `source: local` and prints `local`

#### Scenario: A file that claims no board does not decide

- **WHEN** the directory holds DUT files for other boards beside the one addressing this board
- **THEN** only the file addressing this board chooses the script, and none of the others is executed

#### Scenario: The configuration directory resolves on Windows

- **WHEN** the call runs on Windows and neither `XDG_CONFIG_HOME` nor `HOME` is set
- **THEN** the local configuration is read from `%APPDATA%\hand\devices\`, and a directory holding no file for the board falls back to the board's package
