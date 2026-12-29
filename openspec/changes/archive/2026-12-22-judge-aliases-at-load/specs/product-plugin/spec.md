# Spec Delta

## MODIFIED Requirements

### Requirement: `channels` carries channel entries

`channels` MAY carry an array of the channel entries `channel-management` defines; it SHALL
carry at most one entry per channel locator, spelled as `control-link` defines. An entry's
`alias` SHALL be usable - non-empty, without ASCII whitespace, not of the form
`word:<digits>` - and unique within the document. The loader SHALL judge both rules when it
loads the document; a breach SHALL fail as `config-invalid` naming the document, the alias
and its channel or channels.

#### Scenario: Unknown member inside a channel entry is ignored

- **WHEN** a `channels` entry carries a member the loader does not implement, such as `rts`
- **THEN** the document still validates and that member has no effect

#### Scenario: Two entries declare the same alias

- **WHEN** two `channels` entries, for `serial:0` and `serial:1`, both declare alias `burn`
- **THEN** the document fails to load as `config-invalid` naming the document, `burn` and both channels

#### Scenario: An alias is not usable

- **WHEN** an entry declares an alias that is empty, holds ASCII whitespace, or is of the form `word:<digits>`, such as `serial:1` or `swd:01`
- **THEN** the document fails to load as `config-invalid` naming the document, the alias and its channel

#### Scenario: The check refuses the broken document

- **WHEN** `hand plugin check` runs on a document that repeats an alias or declares an unusable one
- **THEN** it exits non-zero, names the file, the alias and the channel or channels on stderr, prints nothing on stdout and writes nothing

#### Scenario: Setup refuses the broken document before publishing

- **WHEN** `hand device setup --from` names a document that repeats an alias or declares an unusable one
- **THEN** the setup fails as `config-invalid` naming the file before any daemon is asked, nothing is published, and the device keeps its previously published package

#### Scenario: A published package carrying such a manifest is invalid

- **WHEN** a board's published package carries a manifest that repeats an alias or declares an unusable one
- **THEN** the package fails validation naming `/product/plugin.pkg`, the board binds with the built-in defaults, `channel ls`, `read`, `attach` and `send` answer with those defaults and no warning, and `hand call`, `hand download` and a lease fail as `config-invalid` naming the package path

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

- **WHEN** channel is empty, whitespace, `serial:00`, `uart:0:1`, null or another non-string
- **THEN** it fails as `config-invalid` naming the document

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
