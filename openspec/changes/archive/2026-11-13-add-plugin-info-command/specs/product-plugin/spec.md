## ADDED Requirements

### Requirement: `plugin info` reports the published package

`hand plugin info --device <HW_ID> [--json]` SHALL read `/product/plugin.pkg` from
one board through the daemon's control session for that board, validate the bytes
as a version 1 package by the format rules this capability states, and report the
package layout. It SHALL start a daemon when none answers, open no control port
itself, and set no deadline of its own.

#### Scenario: The published package is reported

- **WHEN** `plugin info` runs for a board whose `/product/plugin.pkg` is the canonical package
- **THEN** it exits 0 and reports `total_bytes` 239 with a `manifest` section at offset 40 and a `script` section after it

#### Scenario: The read goes through the held session

- **WHEN** `plugin info` runs while a daemon holds the board's control port
- **THEN** the bytes arrive as `fs.get` blocks read on that session, the command opens no port, and no second daemon is started

#### Scenario: An unknown type is reported, not refused

- **WHEN** the stored package carries an entry of type `3` beside the manifest and script
- **THEN** the command exits 0 and reports that section with its `type`, `offset` and `length` and no `name`

### Requirement: `plugin info` reads and interprets nothing

The command SHALL write nothing to the board: it makes no `fs.put` and no
`fs.remove`. It SHALL interpret nothing either: the script section is reported as
a section, never executed or parsed, and no document, model, version or channel
is derived from the manifest.

#### Scenario: The board keeps its file

- **WHEN** `plugin info` succeeds
- **THEN** the stored bytes are unchanged, because no `fs.put` and no `fs.remove` was sent

#### Scenario: The script is not executed

- **WHEN** the stored script section holds Python source
- **THEN** the command reports the section's offset and length and runs nothing

### Requirement: `plugin info` failures keep their meaning

A failure SHALL print nothing on stdout and exit non-zero per `cli-conventions`.
`--device` naming no enumerated board SHALL be `channel-not-found`. A control port
that cannot be opened, and an exchange that fails without a board answer, SHALL be
`channel-offline`. A path the link refuses SHALL be `invalid-request`, and a daemon
older than `device.read` SHALL be `ipc-unavailable` naming the method.

#### Scenario: The board cannot be reached

- **WHEN** the selected board's control port cannot be opened
- **THEN** the command fails as `channel-offline` naming the board and the reason, because the port it needs is the board's control port, not a product channel

#### Scenario: The selector names no board

- **WHEN** `--device` names a hardware ID that does not enumerate
- **THEN** the command fails as `channel-not-found` and prints nothing on stdout

#### Scenario: An older daemon is named

- **WHEN** the daemon does not implement `device.read`
- **THEN** the command fails as `ipc-unavailable`, names the method, and prints nothing on stdout

### Requirement: `config-invalid` names what the package lacks

A path that stores no file, which the board answers as `path-unknown`, and bytes
that break any rule of the package format SHALL both fail the command as
`config-invalid` naming the path and the reason - the absence, or the first rule
that broke. Neither SHALL be reported as a layout, and stdout SHALL stay empty.
The absence SHALL also carry a hint naming `hand device provision` as the command
that publishes the file.

#### Scenario: Nothing is published

- **WHEN** the board stores no `/product/plugin.pkg` and answers `path-unknown`
- **THEN** the command fails as `config-invalid`, names that path, hints that `hand device provision` publishes it, prints nothing on stdout, and exits non-zero

#### Scenario: Truncated file is refused

- **WHEN** the stored file is shorter than the length its header declares
- **THEN** the command fails as `config-invalid`, reports no layout, and prints nothing on stdout

#### Scenario: Refusal names the rule

- **WHEN** any format rule fails
- **THEN** stderr names `/product/plugin.pkg` and the rule, and stdout stays empty

### Requirement: Any other board answer is `channel-offline`

A board answer of any kind other than `path-unknown` - `unsupported-method`,
`invalid-params`, `malformed-frame`, `store-full` - SHALL fail the command as
`channel-offline`, carrying the board's own text and naming the board. It SHALL NOT
be reported as `config-invalid` and SHALL NOT produce a layout.

#### Scenario: A board refusal is not a package fault

- **WHEN** the board answers the read with `malformed-frame`
- **THEN** the command fails as `channel-offline` naming the board and the board's text, and stdout stays empty

### Requirement: Every header rule decides the stored bytes

The reader SHALL refuse a package whose magic is not `HPKG`, whose version is not
1, whose `header_len` is not `16 + entry_count * 12`, whose `entry_size` is not
12, and whose `total_len` is not the file length with the last section ending
there.

#### Scenario: Wrong magic is refused

- **WHEN** the first four bytes are not `HPKG`
- **THEN** the command fails as `config-invalid` naming the magic, and no layout is reported

#### Scenario: Wrong version is refused

- **WHEN** the header's version is not 1
- **THEN** the command fails as `config-invalid` naming the version, and no layout is reported

#### Scenario: A header that disagrees with the file is refused

- **WHEN** `total_len` is not the file length, or the last section ends before it
- **THEN** the command fails as `config-invalid` naming that arithmetic

### Requirement: Every table rule decides the stored bytes

The reader SHALL refuse a package that carries reserved type `0`, that misses or
repeats a manifest or script entry, whose entries are not strictly ascending by
type, and whose sections are misaligned, overlapping, below `header_len`, out of
bounds or separated by a non-zero byte.

#### Scenario: A missing script section is refused

- **WHEN** the stored file carries a manifest entry but no script entry
- **THEN** the command fails as `config-invalid` naming that rule

#### Scenario: Non-zero padding is refused

- **WHEN** a byte between two sections is not `0`
- **THEN** the command fails as `config-invalid` naming the padding

### Requirement: `plugin info` reports the same package object as the check

With `--json` the command SHALL print exactly one object with `hw_id`, `path` and
`package`; `package` SHALL carry integer `total_bytes` and `sections`, each
carrying `type`, `name` of `manifest` or `script` when the type names one, `offset`
and `length`. It SHALL carry no `size`, no `dut` and no document member.

#### Scenario: The board and the check agree

- **WHEN** the stored package equals the package `hand plugin check` builds from a document and both run with `--json`
- **THEN** the two `package` objects are equal, because both are rendered from the same layout type by the same code

#### Scenario: Text mode prints the same facts

- **WHEN** the command runs without `--json`
- **THEN** stdout carries the hardware ID, the path, `total_bytes` and each section's type, name, offset and length as readable text, not JSON
