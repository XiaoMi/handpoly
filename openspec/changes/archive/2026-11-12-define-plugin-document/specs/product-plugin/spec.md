## MODIFIED Requirements

### Requirement: Product plugin document

A product plugin's document SHALL be one JSON document named `plugin.json` whose
members mean exactly what this requirement says:

- `version` MAY carry a non-empty string. It names the product revision a person
  reads; no behaviour depends on its value, and a reader reports it.
- `model` SHALL carry a non-empty string without ASCII whitespace. It names the
  product family; no behaviour depends on it beyond reporting.
- `script` SHALL carry the relative path of the one file that travels to a board.
- `channels` MAY carry an array of the channel entries `channel-management`
  defines, one per canonical channel at most.

A member the document omits SHALL take no value. A member the loader does not
know SHALL be ignored, both at the document's own level and inside a channel
entry, so a document written for a newer host still loads on an older one.

#### Scenario: Document declares a product

- **WHEN** a plugin document declares `model` `lock`, `script` `actions.py` and one `channels` entry at 921600 baud
- **THEN** it validates and that baud rate becomes serial:0's product default

#### Scenario: Version is carried but not interpreted

- **WHEN** a plugin document declares `version` `0.1.0`
- **THEN** it validates, and no behaviour depends on the value beyond reporting it

#### Scenario: Model is carried but not interpreted

- **WHEN** a plugin document declares `model` `lock`
- **THEN** it validates, and no behaviour depends on the value beyond reporting it

#### Scenario: Unknown member is ignored

- **WHEN** a plugin document carries a member the loader does not implement, such as `targets`
- **THEN** the document still validates and that member has no effect

#### Scenario: Unknown member inside a channel entry is ignored

- **WHEN** a `channels` entry carries a member the loader does not implement, such as `rts`
- **THEN** the document still validates and that member has no effect

#### Scenario: Model is malformed

- **WHEN** `model` is absent, empty, or contains ASCII whitespace
- **THEN** the document fails as `config-invalid` naming the file

### Requirement: Plugin references resolve against the document

Every path a plugin document declares SHALL resolve relative to the directory
holding `plugin.json`, never relative to the working directory or to the DUT file
that references the plugin. The `script` path SHALL name an existing, readable
regular file whose bytes are UTF-8 text. A `script` MAY resolve outside the
directory holding the document, so products may share one script: living
elsewhere SHALL NOT be refused, and a reader MAY report it.

#### Scenario: Resolution ignores the working directory

- **WHEN** a command runs from an unrelated directory and loads a plugin whose `script` is `actions.py`
- **THEN** the sibling `actions.py` is found and the document validates

#### Scenario: A shared script outside the plugin directory

- **WHEN** `plugin.json` declares `script` `../shared/actions.py`, which exists and reads as text
- **THEN** the document validates and that file is the script the package carries

#### Scenario: Script is absent

- **WHEN** `script` names a file that does not exist
- **THEN** the document fails as `config-invalid` naming both the plugin document and the missing script

#### Scenario: Script is a directory

- **WHEN** `script` names a directory rather than a regular file
- **THEN** the document fails as `config-invalid` naming both the plugin document and that path

## ADDED Requirements

### Requirement: The document is one UTF-8 JSON object

The document SHALL be UTF-8 text holding exactly one JSON object: no byte-order
mark, and nothing after that object except JSON whitespace. The same member name
SHALL NOT appear twice in one JSON object, at the document's own level or inside
any object nested in it, including a channel entry. A document that repeats a
name SHALL fail as `config-invalid`, naming the file and the repeated name, so a
value an author believed they had written is never silently replaced.

#### Scenario: Repeated member at the document's level

- **WHEN** a document declares `model` twice in one object
- **THEN** it fails as `config-invalid`, naming the file and `model`

#### Scenario: Repeated member inside a channel entry

- **WHEN** one `channels` entry declares `baud_rate` twice
- **THEN** the document fails as `config-invalid`, naming the file and `baud_rate`

#### Scenario: Bytes follow the object

- **WHEN** a document holds one JSON object followed by a second value
- **THEN** it fails as `config-invalid` naming the file

#### Scenario: Byte-order mark

- **WHEN** the document begins with a UTF-8 byte-order mark
- **THEN** it fails as `config-invalid` naming the file

#### Scenario: Not UTF-8

- **WHEN** the document's bytes are not valid UTF-8
- **THEN** it fails as `config-invalid` naming the file

### Requirement: The check reports the package a document would build

`hand plugin check <plugin.json> [--json]` SHALL validate one plugin document by
the rules the loader and the package builder apply, and SHALL report the package
that document would produce. It SHALL write no file, open no port, start no
daemon and require no board. A document that fails SHALL fail as `config-invalid`
naming the file, print nothing on stdout, and exit non-zero per `cli-conventions`.

#### Scenario: A document reports its package

- **WHEN** `hand plugin check` runs on the fixture document that produces the canonical package
- **THEN** it exits 0 and reports `total_bytes` 239 with a `manifest` section at offset 40 and a `script` section after it

#### Scenario: A broken document prints no payload

- **WHEN** `hand plugin check` runs on a document that repeats `model`
- **THEN** it exits non-zero, names the file and `model` on stderr, and prints nothing on stdout

#### Scenario: The check has no side effects

- **WHEN** `hand plugin check` runs with no board attached and no daemon running
- **THEN** it answers from the files alone and writes nothing

### Requirement: The check's object members are fixed

With `--json` the check SHALL print exactly one object with `document` (absolute
path), `model`, `version` (the string or `null`), `script` (`path`, integer
`bytes`, boolean `outside`), `channels` (the declared entries in document order)
and `package` (integer `total_bytes` and
`sections`, each carrying `type`, `name` of `manifest` or `script`, `offset` and
`length`). The default mode SHALL print the same facts as readable text.

#### Scenario: A shared script is reported, not refused

- **WHEN** the document's `script` lies outside the document's directory
- **THEN** the check succeeds and `script.outside` is `true`

#### Scenario: Declared channels are reported

- **WHEN** a document declares one `serial:0` entry with a baud rate and an alias
- **THEN** `channels` holds that one entry, carrying that baud rate and alias
