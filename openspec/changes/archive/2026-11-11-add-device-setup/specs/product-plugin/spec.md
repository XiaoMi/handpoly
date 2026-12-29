# Spec Delta

## Purpose

Describes the per-product document that declares a product's model, the script a board runs and the channel defaults its benches share, and the rules that let a host resolve that document before anything is pushed to a board.

## ADDED Requirements

### Requirement: Product plugin document

A product plugin's document SHALL be one JSON document named `plugin.json`. It SHALL accept `version`, `model`, `script` and `channels`: `version` a non-empty string, `model` a non-empty string without ASCII whitespace, `script` a relative path, and `channels` an array of the channel entries `channel-management` defines. A member the document omits SHALL take no value, and a member the loader does not know SHALL be ignored.

#### Scenario: Document declares a product

- **WHEN** a plugin document declares `model` `lock`, `script` `actions.py` and one `channels` entry at 921600 baud
- **THEN** it validates and that baud rate becomes serial:0's product default

#### Scenario: Version is carried but not interpreted

- **WHEN** a plugin document declares `version` `0.1.0`
- **THEN** it validates, and no behaviour depends on the value beyond reporting it

#### Scenario: Unknown member is ignored

- **WHEN** a plugin document carries a member the loader does not implement, such as `targets`
- **THEN** the document still validates and that member has no effect

#### Scenario: Model is malformed

- **WHEN** `model` is absent, empty, or contains ASCII whitespace
- **THEN** the document fails as `config-invalid` naming the file

### Requirement: Plugin references resolve against the document

Every path a plugin document declares SHALL resolve relative to the directory holding `plugin.json`, never relative to the working directory or to the DUT file that references the plugin. The `script` path SHALL name an existing, readable regular file.

#### Scenario: Resolution ignores the working directory

- **WHEN** a command runs from an unrelated directory and loads a plugin whose `script` is `actions.py`
- **THEN** the sibling `actions.py` is found and the document validates

#### Scenario: Script is absent

- **WHEN** `script` names a file that does not exist
- **THEN** the document fails as `config-invalid` naming both the plugin document and the missing script

### Requirement: The script is self-contained

The `script` member SHALL name a file that imports nothing provided by another file in its own directory, because that one file is what later travels to a board and a sibling import would resolve on the host while failing there. A script importing a module the host resolves outside its directory SHALL validate.

#### Scenario: Sibling module is imported

- **WHEN** `actions.py` contains `from helpers import reset` and `helpers.py` sits beside it
- **THEN** the document fails as `config-invalid`, naming the import

#### Scenario: Standard library import

- **WHEN** `actions.py` imports `time` and `machine`
- **THEN** the document validates

### Requirement: A plugin failure degrades at load and fails at install

A plugin document that cannot be read SHALL be treated as absent while loading configuration rather than as a fatal fault: the affected DUT SHALL keep the entries its own file declares, take built-in defaults for every field those entries omit, and produce one warning naming the plugin. `hand device setup` SHALL treat the same failure as fatal and write nothing.

#### Scenario: Plugin disappears after a valid install

- **WHEN** a DUT file references a plugin whose document has since been deleted
- **THEN** `channel ls`, `read`, `attach` and `send` keep answering with that DUT's own entries and built-in defaults, and one warning names the plugin

#### Scenario: Install refuses a broken plugin

- **WHEN** `hand device setup` resolves a template whose plugin document is missing or malformed
- **THEN** it fails as `config-invalid` and writes no file

#### Scenario: Warning is not repeated

- **WHEN** reconciliation keeps failing on the same plugin
- **THEN** that warning appears once until the failure changes or the plugin loads
