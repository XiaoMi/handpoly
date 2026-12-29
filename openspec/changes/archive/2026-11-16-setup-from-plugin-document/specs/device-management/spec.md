## ADDED Requirements

### Requirement: Plugin document and installed binding

`--from` SHALL name a plugin document, which SHALL declare `model` and `script` and MAY declare `channels` and `download`. The installed document SHALL declare exactly `alias`, `hw_id` and `plugin`, in that order: `alias` from `--alias` or the document's `model`, `hw_id` the requested board, `plugin` the absolute path `--from` resolves to. It SHALL copy no other product member and record no package fact: no published
path, no size and no timestamp.

#### Scenario: The alias defaults to the model

- **WHEN** `--alias` is omitted and the document declares `"model": "lock"`
- **THEN** the installed document declares `alias` `lock` and the command reports `dut` `lock`

#### Scenario: An explicit alias wins

- **WHEN** `--alias bench-lock` is given for a document whose `model` is `lock`
- **THEN** the installed document and the reported `dut` both say `bench-lock`, and `lock` names nothing

#### Scenario: Plugin path becomes absolute

- **WHEN** `--from` is given as the relative path `plugins/lock/plugin.json`
- **THEN** the installed document declares `plugin` as that document's canonical absolute path, which resolves from any working directory

#### Scenario: The retired wrapper is refused

- **WHEN** `--from` names the old template shape, which declares `alias` and `plugin` and no `model`
- **THEN** setup fails as `config-invalid` naming that document, creates no directory, and sends no request

#### Scenario: No product member is copied

- **WHEN** the document declares `channels` and `download`
- **THEN** the installed document holds only `alias`, `hw_id` and `plugin`

#### Scenario: Product channel defaults still apply

- **WHEN** a binding installed from a document declaring a channel's `baud_rate` is read
- **THEN** that channel takes the declared value as its default without the binding holding a copy

#### Scenario: No package fact is recorded

- **WHEN** setup installs a binding for a package it published
- **THEN** the written document holds no member naming the published path, its size or a time

### Requirement: `device setup` publishes the package, then writes the binding

Only when the host rules pass SHALL setup publish the built package at `/product/plugin.pkg` through
the daemon's control session for the board, as one request the daemon completes as a write, a
read-back and a comparison of the bytes in one turn. It SHALL write
`${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/<HW_ID>.json` only when the daemon answers that the
bytes agree, and SHALL start a daemon lazily when none answers while opening no port itself.

#### Scenario: A plugin document is installed

- **WHEN** a valid plugin document and a 16-digit hardware ID are given, the configuration directory holds no conflicting alias, and that board has a control port
- **THEN** the package is published at `/product/plugin.pkg` and read back identical, `<HW_ID>.json` is created, the command exits `0`, and it reports the alias, the hardware ID, the written path, the published path and the size

#### Scenario: Board is unplugged and no daemon runs

- **WHEN** the board is absent, or no daemon is running and none can be started, and a valid plugin document and hardware ID are given
- **THEN** the command fails as `device-provision-failed` or with the lifecycle kind that names the daemon fault, nothing is published, and no file is written

#### Scenario: Running twice writes the same document

- **WHEN** setup runs again with the same plugin document and hardware ID
- **THEN** the same bytes are published and confirmed again, the file's bytes after the second run equal its bytes after the first, and the command exits `0`

### Requirement: Alias conflicts are refused, never resolved

Setup SHALL fail as `config-invalid`, naming both files, when the alias it would install is already
claimed by another hardware ID, because an alias is a name a person assigned to a board. That
precheck SHALL run before the board is touched, so a refused conflict publishes nothing. Setup SHALL
replace a file that declares the same hardware ID without treating it as a conflict, and SHALL skip
a sibling that does not parse while prechecking.

#### Scenario: Alias belongs to another board

- **WHEN** another file already claims `lock-1` under a different `hw_id`
- **THEN** setup fails, names both files, hints that the other file is removed when this board replaces it, and publishes nothing

#### Scenario: Same board, same alias

- **WHEN** the hardware ID's own file exists with the same alias and that board has a control port
- **THEN** setup publishes the package, replaces that file, and exits `0`

#### Scenario: Broken sibling does not block

- **WHEN** another file in the directory is unparsable and the board has a control port
- **THEN** setup skips it, publishes the package, installs the binding, and exits `0`

### Requirement: Host-side faults are distinguishable

A host-side fault SHALL fail as `config-invalid` before any daemon is asked: an invalid `--alias`,
an unreadable or invalid `--from` document, a script that cannot travel, or an alias another
hardware ID claims.

#### Scenario: The document is broken

- **WHEN** the `--from` document does not parse, or the script it declares cannot travel
- **THEN** the command fails as `config-invalid` before any daemon request is sent

## MODIFIED Requirements

### Requirement: Minimal identity configuration

Optional DUT identity configurations SHALL be JSON files in `${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`, each declaring string fields `alias` and `hw_id`. `alias` SHALL be non-empty and contain no ASCII whitespace. A file MAY also declare `plugin` and `channels`, which discovery SHALL ignore. A missing directory SHALL mean no configured DUTs; invalid or conflicting files SHALL fail as `config-invalid` and name the relevant file.

#### Scenario: Configuration declares an alias

- **WHEN** a configuration contains `{ "alias": "front-lock", "hw_id": "05B8FFD649769855" }`
- **THEN** discovery identifies that hardware ID as `front-lock`

#### Scenario: Configuration directory is absent

- **WHEN** the identity configuration directory does not exist
- **THEN** discovery proceeds with no configured DUTs instead of failing

#### Scenario: Hardware identity is claimed twice

- **WHEN** two configuration files claim the same `hw_id`, or two files declare the same `alias`
- **THEN** discovery fails as `config-invalid`, names the conflicting files, and emits no device list

#### Scenario: Installed binding is discovered

- **WHEN** a file written by `device setup` declares `alias`, `hw_id` and `plugin`
- **THEN** discovery reports that DUT under its alias and ignores the product-side member

#### Scenario: Plugin is unreachable

- **WHEN** a configured DUT references a plugin whose document cannot be read
- **THEN** discovery still reports that DUT instead of failing

### Requirement: `device setup` settles the host rules first

`hand device setup --from <FILE> --device <HW_ID> [--alias <ALIAS>] [--json]` SHALL settle every host-side rule before touching a board: the hardware ID, an explicit alias, the plugin document and its package, the final alias (`--alias`, else `model`), an alias another hardware ID claims, and the document it would install. `--device` SHALL be exactly 16 uppercase hexadecimal digits; `--from` and `--device` SHALL be required, `--alias` optional.

#### Scenario: Hardware ID is malformed

- **WHEN** `--device` is short, lowercase, or not hexadecimal
- **THEN** the argument parser rejects the invocation before any file is read

#### Scenario: Explicit alias is malformed

- **WHEN** `--alias` is empty or contains ASCII whitespace
- **THEN** setup fails as `config-invalid` naming the value and `--alias`, creates no directory, and sends no request

### Requirement: A failed setup writes nothing

A setup that fails at any step SHALL leave the set of files in the configuration directory unchanged,
and a failure before the publish SHALL also leave the board's `/product/plugin.pkg` unchanged. No
directory SHALL be created and no temporary file SHALL be written before the publish answers. The
target path SHALL never hold a partial document, and a process killed while writing SHALL leave at
most one temporary file beside it, whose name SHALL NOT end in `.json`.

#### Scenario: Plugin does not resolve

- **WHEN** the plugin document named by `--from` cannot be read and the configuration directory does not exist either
- **THEN** setup fails before any daemon request, the directory is not created, and the board's package is untouched

#### Scenario: Interrupted before completion

- **WHEN** the process is killed while installing onto a hardware ID that had no file
- **THEN** no file exists at that path, at most one temporary file whose name does not end in `.json` is left in the directory, and a run that reaches the write replaces it

#### Scenario: A refused put leaves the binding as it was

- **WHEN** the board answers the put with an error
- **THEN** the command fails as `device-provision-failed` and the configuration directory keeps exactly the files it had

### Requirement: Setup output

With `--json`, setup SHALL print one object with exactly the string members `dut`, `hw_id`, `file` and
`path` and the integer member `size`, in that order. Its default mode SHALL print those five values as
indented text. `dut` SHALL be the installed alias - `--alias`, else the document's `model` - `hw_id`
the requested hardware ID, `file` the written path, and `path` and `size` the daemon's confirmed
answer. Nothing SHALL be printed before every step succeeded.

#### Scenario: JSON output

- **WHEN** `hand device setup --from plugins/lock/plugin.json --device 05B8FFD649769855 --json` succeeds
- **THEN** stdout is one object `{"dut": "...", "hw_id": "...", "file": "...", "path": "/product/plugin.pkg", "size": 239}` and nothing else

#### Scenario: Default output

- **WHEN** the same install runs without `--json`
- **THEN** stdout carries the same five values as readable text, not JSON

#### Scenario: A failure prints nothing

- **WHEN** any step fails
- **THEN** stdout stays empty and the object is never partially printed

## REMOVED Requirements

### Requirement: Template and installed document

**Reason**: The wrapper document is gone, so the rules about its members - declaring `alias`,
declaring no `hw_id`, carrying `channels` to copy - no longer describe any installed binding. The
binding is now three facts built from the plugin document and the command line.

**Migration**: Run `hand device setup --from <plugin.json> --device <HW_ID>` instead of passing a
template, adding `--alias <ALIAS>` when the bench needs a name other than the document's `model`.
The alias a template declared becomes that flag's value. A `channels` entry the template held is not
re-applied by setup: an entry the plugin document also declares is still that channel's product
default, but a per-bench override the plugin does not declare must be written after setup with
`hand channel set`.

### Requirement: `device setup` publishes before it writes the binding

**Reason**: One scenario is named "Template is installed" and states that premise, and the loader's
rules do not let a delta rename a scenario in place - only add to a block or remove it whole. The
publish-then-write contract is unchanged, so the requirement is restated whole with the plugin
document as the installed input.

**Migration**: None: the order, the one `device.provision` request, the read-back comparison, the
lazy daemon start and the lazy local write are the same, and an existing invocation keeps working
once `--from` names a plugin document. The restated requirement is "`device setup` publishes the
package, then writes the binding".

### Requirement: Provisioning failures are distinguishable

**Reason**: Its body enumerates "an unreadable or invalid template" and its scenario is named for a
template, and a delta cannot rename a scenario in place. The rule is unchanged; it is restated in
"Host-side faults are distinguishable" with the plugin document as the input.

**Migration**: None: every host-side fault is still `config-invalid` before any daemon is asked.

### Requirement: Conflicts are refused, never resolved

**Reason**: One scenario is named "Same board, new template", a premise the change removes, and a
delta cannot rename a scenario in place. The refusal rule is unchanged, so the requirement is
restated whole with the alias coming from `--alias` or the document's `model`.

**Migration**: None: another hardware ID claiming the installed alias is still refused naming both
files, the same hardware ID is still replaced, and a broken sibling is still skipped.
