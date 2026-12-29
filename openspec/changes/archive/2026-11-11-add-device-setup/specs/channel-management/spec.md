# Spec Delta

## MODIFIED Requirements

### Requirement: Canonical channels and aliases

Every bound board SHALL expose `serial:0` through `serial:3`. Configuration MAY give a channel an alias and serial settings, merged from the DUT file's entry and the plugin's entry for that channel, where the file wins. Uniqueness SHALL be judged on the merged entry, only the merged alias SHALL resolve, and a spelling of the form `serial:<digits>` SHALL be reserved and rejected.

#### Scenario: Unconfigured board

- **WHEN** an implicit DUT is bound with no channel configuration
- **THEN** all four canonical channels are available with default serial settings and buffer capacities

#### Scenario: Alias resolves

- **WHEN** configuration assigns alias `burn` to `serial:0`
- **THEN** every command accepting `burn` operates on `serial:0` and reports the canonical name in its result

#### Scenario: Settings without an alias

- **WHEN** a channel entry overrides only `baud_rate` and omits `alias`
- **THEN** the override is valid and the listed channel retains a null alias

#### Scenario: Plugin supplies the alias

- **WHEN** the plugin declares `com` for `serial:0` and the DUT file has no `serial:0` entry
- **THEN** `--channel com` resolves to `serial:0` for that DUT

#### Scenario: Shadowed alias stops resolving

- **WHEN** the plugin declares `com` for `serial:0` and the DUT file's `serial:0` entry declares `console`
- **THEN** `--channel console` resolves to `serial:0`, `--channel com` fails as `channel-not-found`, and `--channel serial:0` keeps working

#### Scenario: Aliases collide after merging

- **WHEN** the plugin declares `com` for `serial:0` and the DUT file declares `com` for `serial:1`
- **THEN** configuration fails as `config-invalid`, naming both documents, and the daemon keeps the last configuration that validated

### Requirement: Channel configuration values

`baud_rate` SHALL be a nonzero `u32`; `buffer_bytes` SHALL be a positive integer fitting the host `usize`, with sub-64-KiB values allowed. `line_ending` SHALL be a JSON string whose decoded UTF-8 bytes are appended, and SHALL be valid when empty. Each field SHALL come from the DUT entry that names it, else from the plugin's entry for that channel, else from the built-in default: 115200 baud, 8 data bits, no parity, one stop bit, no flow control, LF, 4 MiB ring.

#### Scenario: Invalid numeric values

- **WHEN** baud or capacity is zero, negative, or overflows its accepted representation
- **THEN** configuration fails as `config-invalid` and names the file

#### Scenario: Small capture capacity

- **WHEN** `buffer_bytes` is a positive value smaller than 64 KiB
- **THEN** the capacity is valid and the ring remains bounded to that size

#### Scenario: Driver rejects a valid baud value

- **WHEN** configuration supplies a nonzero `u32` baud rate that the serial driver cannot apply
- **THEN** the affected channel becomes `offline` at open time rather than being misreported as malformed JSON

#### Scenario: Product default applies

- **WHEN** the plugin declares 921600 baud for `serial:0` and the DUT file has no entry for it
- **THEN** that channel opens at 921600 with the other fields at their built-in defaults

#### Scenario: Per-DUT override wins

- **WHEN** the plugin declares 921600 baud and the DUT file's `serial:0` entry declares 115200
- **THEN** that channel opens at 115200

#### Scenario: Neither declares the field

- **WHEN** the plugin's entry and the DUT file's entry both omit `parity`
- **THEN** that channel opens with no parity

### Requirement: Channel listing

When a board is bound, `hand channel ls [--dut <DUT>] [--json]` SHALL report four rows in locator order with `dut`, `channel`, `alias`, `transport`, and `state`. The table headers SHALL be `DUT`, `CHANNEL`, `ALIAS`, `TRANSPORT`, and `STATE`. A configuration warning SHALL be user-visible as one stderr line by default and as an optional `warning` member with `--json`, present when the last load failed or a product plugin degraded, and omitted when the load validated and every plugin loaded.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object whose members are a `channels` array and, only after a failed configuration load or a plugin degradation, a `warning` string, aliases use `null` when absent, transport is `serial`, and rows run from `serial:0` to `serial:3`

#### Scenario: Configuration warning in text mode

- **WHEN** the last configuration load failed and `hand channel ls` runs without `--json`
- **THEN** one warning line naming the failure goes to stderr and stdout carries only the table

#### Scenario: Configuration warning in JSON mode

- **WHEN** the last configuration load failed and `hand channel ls --json` runs
- **THEN** the object carries that warning as `warning` and `channels` still lists the rows of the last valid configuration

#### Scenario: Plugin degradation warning in JSON mode

- **WHEN** the last configuration load validated but a DUT's plugin document cannot be read, so that DUT keeps its own entries and takes built-in defaults for the rest
- **THEN** the object carries that plugin's warning as `warning` and `channels` still lists the rows of the validated configuration

#### Scenario: Plugin degradation warning in text mode

- **WHEN** the last configuration load validated but a plugin document cannot be read and `hand channel ls` runs without `--json`
- **THEN** one warning line naming that plugin goes to stderr and stdout carries only the table

#### Scenario: No warning when the configuration is valid

- **WHEN** the last configuration load validated and every referenced plugin document loaded
- **THEN** the object has no `warning` member, not even `null`, and stderr carries no notice

#### Scenario: Lent listing

- **WHEN** a channel is lent and no global configuration, discovery, or attribution failure blocks listing
- **THEN** its existing `state` field is `lent` and no lease, holder, token, or port field is added

#### Scenario: Nothing has been bound

- **WHEN** configuration is valid or absent, every referenced plugin document loaded, no HAND board is online, and no earlier binding exists
- **THEN** the list is empty, human output says no channels were found, JSON is `{"channels":[]}`, and the command exits `0`

### Requirement: Channel settings are written by `channel set`

`hand channel set <CHANNEL> [--dut <DUT>]` SHALL write the settings it names into one DUT's configuration file, requiring at least one: the serial settings, the channel `alias`, or a repeatable `--unset <FIELD>` that removes a member. Every other top-level member, every other entry and the selected entry's unnamed fields SHALL keep their value and order, and the rendered document SHALL be validated with the loader's rules before the write. No lock is taken and the write is not atomic.

#### Scenario: Settings and their accepted values

- **WHEN** the caller sets `--alias`, `--baud`, `--data-bits` (5 through 8), `--parity` (`none`, `odd`, `even`), `--stop-bits` (1 or 2), `--flow-control` (`none`, `software`, `hardware`), `--line-ending` (`lf`, `cr`, `crlf`, `none`) or `--buffer-bytes`
- **THEN** each accepted value is written as that entry's matching field and an absent flag leaves its field as the file had it

#### Scenario: New entry

- **WHEN** the DUT file has no entry for `serial:0` and the caller runs `hand channel set serial:0 --baud 9600`
- **THEN** the file gains one entry holding `channel` and `baud_rate`, and the command exits `0`

#### Scenario: Only the named fields change

- **WHEN** an entry already sets an alias and `data_bits`, and the caller sets only `--baud`
- **THEN** `baud_rate` changes while the alias, `data_bits`, the other entries' fields, the `channels` order and every other top-level member stay as they were

#### Scenario: Alias names the channel

- **WHEN** the caller passes an alias the selected DUT declares
- **THEN** the canonical channel's entry is written and the result reports the canonical name

#### Scenario: Unset field names

- **WHEN** the caller passes `--unset` with `alias`, `baud_rate`, `data_bits`, `parity`, `stop_bits`, `flow_control`, `line_ending` or `buffer_bytes`
- **THEN** that member is removed; any other name, or a field named both for writing and for removal, is rejected through the argument parser's diagnostics before any file is read

#### Scenario: Channel alias is written

- **WHEN** the caller runs `hand channel set serial:2 --alias burn` and the DUT declares no other channel as `burn`
- **THEN** the entry gains `"alias": "burn"` and the file stays otherwise unchanged

#### Scenario: An override is removed

- **WHEN** the caller runs `hand channel set serial:0 --unset baud_rate`
- **THEN** that entry no longer declares `baud_rate`, so the plugin default applies again, and the command exits `0`

#### Scenario: Unset names nothing the entry declares

- **WHEN** the caller unsets a field the selected entry does not declare
- **THEN** the file is byte-identical and the command still exits `0`

#### Scenario: Alias collides after merging

- **WHEN** `--alias` would make two channels of the DUT claim the same merged alias, counting the plugin's aliases
- **THEN** the command fails as `config-invalid` naming the collision and writes nothing

#### Scenario: Sole configuration file

- **WHEN** exactly one resolvable DUT file exists and the caller omits `--dut`
- **THEN** that file receives the write

#### Scenario: Selector names the file

- **WHEN** `--dut` is that file's alias and, separately, its `hw_id`
- **THEN** both invocations write that file and neither needs a board

#### Scenario: Ambiguous DUT

- **WHEN** two valid DUT files exist and the caller omits `--dut`
- **THEN** the command fails as `invalid-request`, names both files, and writes nothing

#### Scenario: No DUT file

- **WHEN** no resolvable DUT file exists
- **THEN** the command fails as `channel-not-found` with a hint that `hand device setup` creates one

#### Scenario: Unknown channel

- **WHEN** the channel is neither canonical nor an alias of the selected DUT
- **THEN** the command fails as `channel-not-found` and writes nothing

#### Scenario: Invalid value

- **WHEN** no setting is given, or a value is outside its accepted range such as `--baud 0`, `--data-bits 9` or `--buffer-bytes 0`
- **THEN** the argument parser rejects the invocation through its own diagnostics before any file is read, and the file is byte-identical

#### Scenario: Named line endings

- **WHEN** `--line-ending` is given as `lf`, `cr`, `crlf` or `none`
- **THEN** the entry holds `"\n"`, `"\r"`, `"\r\n"` or `""` respectively

#### Scenario: Failed or interrupted write

- **WHEN** the write fails, or the process dies while writing
- **THEN** the file may be empty or hold part of the document; the daemon warns and keeps the last configuration that validated, and `set` refuses that file until a person repairs or removes it

#### Scenario: Overlapping runs

- **WHEN** two `set` runs write the same file at the same time
- **THEN** both may exit `0`, either edit may be lost, a reader in flight may see an empty or partial file, and the file may end holding one document followed by part of the other because no lock and no temporary file is used

#### Scenario: File changed during the write

- **WHEN** the file's modification time or size differs between the read and the write
- **THEN** the write still completes, the exit status stays `0`, and the result carries the warning `configuration file changed on disk during this write`; nothing is retried and no lock is taken

#### Scenario: Output

- **WHEN** `--json` is passed
- **THEN** stdout is one object with `dut`, `channel`, `file` and, only when there is something to report, `warning`; the default mode prints the three values as text and any warning on stderr
