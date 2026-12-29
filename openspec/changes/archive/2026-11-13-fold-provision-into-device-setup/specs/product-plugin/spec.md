## MODIFIED Requirements

### Requirement: `config-invalid` names what the package lacks

A path that stores no file, which the board answers as `path-unknown`, and bytes
that break any rule of the package format SHALL both fail the command as
`config-invalid` naming the path and the reason - the absence, or the first rule
that broke. Neither SHALL be reported as a layout, and stdout SHALL stay empty.
The absence SHALL also carry a hint naming `hand device setup` as the command that
publishes the file.

#### Scenario: Nothing is published

- **WHEN** the board stores no `/product/plugin.pkg` and answers `path-unknown`
- **THEN** the command fails as `config-invalid`, names that path, hints that `hand device setup --from <FILE> --device <hw_id>` publishes it, prints nothing on stdout, and exits non-zero

#### Scenario: Truncated file is refused

- **WHEN** the stored file is shorter than the length its header declares
- **THEN** the command fails as `config-invalid`, reports no layout, and prints nothing on stdout

#### Scenario: Refusal names the rule

- **WHEN** any format rule fails
- **THEN** stderr names `/product/plugin.pkg` and the rule, and stdout stays empty

### Requirement: The board copy is a section of the published package

When the fallback is used, the script SHALL be the script section of `/product/plugin.pkg`, read over
the session the daemon already holds and located with the same structural reader `plugin info` uses.
An absent package, one that breaks a format rule, or one with no script section SHALL fail as
`config-invalid`, hinting `hand device setup` when nothing is published.

#### Scenario: The section is executed, not the whole file

- **WHEN** the fallback reads a package whose script section is at offset 152 with length 87
- **THEN** exactly those 87 bytes are sent to the REPL, and the manifest section is never sent

#### Scenario: Nothing is published

- **WHEN** the board stores no `/product/plugin.pkg` and the local configuration is absent
- **THEN** the command fails as `config-invalid` naming that path and hinting that `hand device setup --from <FILE> --device <hw_id>` publishes it
