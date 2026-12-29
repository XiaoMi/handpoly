# Spec Delta

## MODIFIED Requirements

### Requirement: Canonical channels and configured aliases

Every bound board SHALL expose `serial:0` through `serial:3`. Optional DUT configuration SHALL assign aliases and serial settings to those channels; each alias SHALL be unique for its DUT and resolve to one canonical channel. Every reconciliation SHALL validate all DUT files. A configuration that does not validate SHALL NOT block `ls`, `read`, `attach` or `send`: the daemon SHALL write one warning line per distinct failure message to the diagnostics log its lifecycle already goes to, naming the failing file, directory or conflict, and SHALL keep running the last whole-directory configuration that validated, or the defaults when none has validated yet in this process. A message is logged again when it changes or after a load validates.

#### Scenario: Unconfigured board

- **WHEN** an implicit DUT is bound with no channel configuration
- **THEN** all four canonical channels are available with default serial settings and buffer capacities

#### Scenario: Alias resolves

- **WHEN** configuration assigns alias `burn` to `serial:0`
- **THEN** every command accepting `burn` operates on `serial:0` and reports the canonical name in its result

#### Scenario: Settings without an alias

- **WHEN** a channel entry overrides only `baud_rate` and omits `alias`
- **THEN** the override is valid and the listed channel retains a null alias

#### Scenario: Conflicting aliases

- **WHEN** two configured channels of one DUT claim alias `burn`
- **THEN** the daemon logs one warning naming the conflicting file and keeps the last configuration that validated

#### Scenario: Broken file after a valid load

- **WHEN** a file that validated is edited into an invalid channel configuration
- **THEN** `ls`, `read`, `attach` and `send` keep answering with the last valid settings and aliases, and the warning names that file

#### Scenario: Invalid configuration at daemon start

- **WHEN** the first reconciliation finds only an invalid channel configuration
- **THEN** `ls`, `read`, `attach` and `send` answer with the default settings and the warning names the failure

#### Scenario: Warning is not repeated

- **WHEN** reconciliation keeps failing with the same message
- **THEN** that log line appears once until the message changes or a load validates

#### Scenario: Warning after recovery

- **WHEN** the configuration validates again and is later broken with the same message
- **THEN** the warning appears again

### Requirement: Channel configuration values

`baud_rate` SHALL be a nonzero `u32`; `buffer_bytes` SHALL be a positive integer fitting the host `usize`, with sub-64-KiB values allowed. `line_ending` SHALL be a JSON string whose decoded UTF-8 bytes are appended, and SHALL be valid when empty. A channel with no entry SHALL use 115200 baud, 8 data bits, no parity, one stop bit, no flow control, an LF line ending, and a 4 MiB ring, and each field an entry omits SHALL take that field's default.

#### Scenario: Invalid numeric values

- **WHEN** baud or capacity is zero, negative, or overflows its accepted representation
- **THEN** configuration fails as `config-invalid` and names the file

#### Scenario: Small capture capacity

- **WHEN** `buffer_bytes` is a positive value smaller than 64 KiB
- **THEN** the capacity is valid and the ring remains bounded to that size

#### Scenario: Driver rejects a valid baud value

- **WHEN** configuration supplies a nonzero `u32` baud rate that the serial driver cannot apply
- **THEN** the affected channel becomes `offline` at open time rather than being misreported as malformed JSON

### Requirement: DUT selection

Channel commands SHALL accept `--dut <DUT>` as a configured alias or `hw_id`. When omitted, they SHALL use the sole bound DUT; when supplied, it SHALL match that DUT. The flag SHALL NOT override attribution ambiguity. `channel set` SHALL be the exception: it selects its DUT from configuration files alone, needs neither a board nor a daemon, matches `--dut` against a file's alias or `hw_id`, fails as `channel-not-found` when a supplied selector matches no file, and fails as `config-invalid` naming both files when it matches an alias of one and a `hw_id` of another.

#### Scenario: Optional DUT on one board

- **WHEN** one board is bound and the caller omits `--dut`
- **THEN** the command addresses that board without additional selection

#### Scenario: DUT does not match

- **WHEN** `ls`, `read`, `attach` or `send` gets `--dut other-lock` that does not identify the bound board
- **THEN** the command fails as `channel-not-found` and performs no channel I/O

#### Scenario: Selection without hardware

- **WHEN** `hand channel set serial:0 --baud 9600` runs with no daemon and no board attached
- **THEN** it addresses the sole configuration file instead of failing for a missing board

#### Scenario: Selector matches nothing

- **WHEN** `hand channel set serial:0 --baud 9600 --dut nope` names no configured alias or `hw_id`
- **THEN** the command fails as `channel-not-found` and writes nothing

#### Scenario: Selector matches two files

- **WHEN** one file's alias and another file's `hw_id` both equal the supplied selector
- **THEN** the command fails as `config-invalid` naming both files and writes nothing

### Requirement: Channel listing

When a board is bound, `hand channel ls [--dut <DUT>] [--json]` SHALL report four rows in locator order with `dut`, `channel`, `alias`, `transport`, and `state`. The table headers SHALL be `DUT`, `CHANNEL`, `ALIAS`, `TRANSPORT`, and `STATE`. A configuration warning SHALL be user-visible: in the default mode as one line on stderr, and with `--json` as an optional `warning` member of the result object, omitted when the last configuration load succeeded.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object whose members are a `channels` array and, only after a failed configuration load, a `warning` string, aliases use `null` when absent, transport is `serial`, and rows run from `serial:0` to `serial:3`

#### Scenario: Configuration warning in text mode

- **WHEN** the last configuration load failed and `hand channel ls` runs without `--json`
- **THEN** one warning line naming the failure goes to stderr and stdout carries only the table

#### Scenario: Configuration warning in JSON mode

- **WHEN** the last configuration load failed and `hand channel ls --json` runs
- **THEN** the object carries that warning as `warning` and `channels` still lists the rows of the last valid configuration

#### Scenario: No warning when the configuration is valid

- **WHEN** the last configuration load validated
- **THEN** the object has no `warning` member, not even `null`, and stderr carries no notice

#### Scenario: Lent listing

- **WHEN** a channel is lent and no global configuration, discovery, or attribution failure blocks listing
- **THEN** its existing `state` field is `lent` and no lease, holder, token, or port field is added

#### Scenario: Nothing has been bound

- **WHEN** configuration is valid or absent, no HAND board is online, and no earlier binding exists
- **THEN** the list is empty, human output says no channels were found, JSON is `{"channels":[]}`, and the command exits `0`

## ADDED Requirements

### Requirement: Channel settings are written by `channel set`

`hand channel set <CHANNEL> [--dut <DUT>]` SHALL write the settings it names into one DUT's configuration file, requiring at least one. Every other top-level member, every other entry and the selected entry's unnamed fields SHALL keep their value and order, and the rendered document SHALL be validated with the loader's rules before the write. No lock is taken and the write is not atomic.

#### Scenario: Settings and their accepted values

- **WHEN** the caller sets `--baud`, `--data-bits` (5 through 8), `--parity` (`none`, `odd`, `even`), `--stop-bits` (1 or 2), `--flow-control` (`none`, `software`, `hardware`), `--line-ending` (`lf`, `cr`, `crlf`, `none`) or `--buffer-bytes`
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
- **THEN** the command fails as `channel-not-found` with a hint that a DUT file is created by hand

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

### Requirement: Channel settings gate on the target file

`hand channel set` SHALL gate the write on the target file alone. A sibling that does not validate SHALL be skipped while resolving and SHALL NOT block the write, and a target file the loader cannot parse SHALL be refused as `config-invalid` naming it, leaving it untouched. The selector SHALL be resolved before the target is read.

#### Scenario: Broken sibling does not block

- **WHEN** another file in the directory is unparsable, invalid, or claims an identity another file claims
- **THEN** the command skips it, writes the target, and exits `0`

#### Scenario: Target file does not validate

- **WHEN** the selected file does not validate before the edit
- **THEN** the command fails as `config-invalid` naming the file and writes nothing

#### Scenario: Selector before target

- **WHEN** the selector matches no file and the target would also be invalid
- **THEN** the command fails as `channel-not-found`, because the selector is checked before the target
