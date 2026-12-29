## MODIFIED Requirements

### Requirement: A plugin failure degrades at load and fails at install

A plugin document that cannot be read SHALL be treated as absent while loading
configuration rather than as a fatal fault: the affected DUT SHALL keep the entries its
own file declares, take built-in defaults for every field those entries omit, and
produce one warning naming the plugin. A command that must run the document SHALL
treat the same failure as fatal and write nothing: `hand device setup` for the
document `--from` names, and `hand download` for the DUT it selects.

#### Scenario: Plugin disappears after a valid install

- **WHEN** a DUT file references a plugin whose document has since been deleted
- **THEN** `channel ls`, `read`, `attach` and `send` keep answering with that DUT's own entries and built-in defaults, and one warning names the plugin

#### Scenario: Install refuses a broken plugin

- **WHEN** `hand device setup` is given a `--from` document that is missing or malformed
- **THEN** it fails as `config-invalid` and writes no file

#### Scenario: Warning is not repeated

- **WHEN** reconciliation keeps failing on the same plugin
- **THEN** that warning appears once until the failure changes or the plugin loads

#### Scenario: A download refuses a broken plugin

- **WHEN** `hand download` selects a DUT whose plugin document cannot be read
- **THEN** it fails as `config-invalid` naming the document, writes nothing to stdout and acquires no lease
