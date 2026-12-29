# Spec Delta

## MODIFIED Requirements

### Requirement: `channels` carries channel entries

`channels` MAY carry an array of the channel entries `channel-management` defines; it SHALL
carry at most one entry per channel locator, spelled as `control-link` defines.

#### Scenario: Unknown member inside a channel entry is ignored

- **WHEN** a `channels` entry carries a member the loader does not implement, such as `rts`
- **THEN** the document still validates and that member has no effect

### Requirement: The download channel names a canonical channel or an alias this document declares

A target's `channel` SHALL be optional; omission SHALL mean no HAND UART. When present it
SHALL be a string naming a channel locator — spelled as `control-link` defines — or one
accepted alias declared by exactly one entry of this document's `channels`. Any other value
or repeated/refused alias SHALL fail as `config-invalid` naming the document and value.
Top-level channel entries SHALL NOT imply a target UART when its channel is absent.

#### Scenario: The channel is canonical

- **WHEN** a target's channel is `serial:2`
- **THEN** it validates whether or not this document's entries include serial:2

#### Scenario: The channel is a locator beyond today's five

- **WHEN** a target's channel is `serial:4`
- **THEN** it validates whether or not this document's entries include `serial:4`

#### Scenario: The channel is an alias this document declares

- **WHEN** this document declares alias `probe` on one channel and the target names `probe`
- **THEN** it validates and names that entry's canonical channel

#### Scenario: The name is neither

- **WHEN** a target names `probe` and this document declares no such alias
- **THEN** it fails as `config-invalid` naming the document and `probe`

#### Scenario: The channel is not a usable alias

- **WHEN** channel is empty, whitespace, `serial:00`, `uart:0`, null or another non-string
- **THEN** it fails as `config-invalid` naming the document, even if an entry claims the refused alias

#### Scenario: Two entries declare the same alias

- **WHEN** two entries declare `probe` and the target names it
- **THEN** it fails as `config-invalid` naming the document and repeated alias

#### Scenario: A bench renames the alias

- **WHEN** a matching local document uses `console` where the cached document uses `probe`
- **THEN** the local target resolves only through its own document; no cached/host alias override is applied

#### Scenario: No channel is intentional

- **WHEN** a valid target omits channel while top-level entries describe UARTs
- **THEN** it validates and uses none of those UARTs

#### Scenario: The channel is the DUT serial port

- **WHEN** a target's `channel` is `swd:0`
- **THEN** the document validates whether or not its `channels` array declares `swd:0`
