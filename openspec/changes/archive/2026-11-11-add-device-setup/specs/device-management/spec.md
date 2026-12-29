# Spec Delta

## ADDED Requirements

### Requirement: `device setup` installs one binding

`hand device setup --from <FILE> --device <HW_ID> [--json]` SHALL validate the template at `--from`, resolve the product plugin it references, precheck the configuration directory for conflicts, and install `${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/<HW_ID>.json`, creating that directory when it is absent. `--device` SHALL be exactly 16 uppercase hexadecimal digits, and both arguments SHALL be required. No board, no daemon and no USB enumeration SHALL be involved.

#### Scenario: Template is installed

- **WHEN** a valid template and a 16-digit hardware ID are given and the configuration directory holds no conflicting alias
- **THEN** `<HW_ID>.json` is created, the command exits `0`, and it reports the alias, the hardware ID and the written path

#### Scenario: Hardware ID is malformed

- **WHEN** `--device` is short, lowercase, or not hexadecimal
- **THEN** the argument parser rejects the invocation before any file is read

#### Scenario: Board is unplugged and no daemon runs

- **WHEN** the board is absent, or no daemon is running, and a valid template and hardware ID are given
- **THEN** the install still completes and exits `0`

#### Scenario: Running twice writes the same document

- **WHEN** setup runs again with the same template and hardware ID
- **THEN** the file's bytes after the second run equal its bytes after the first, and the command exits `0`

### Requirement: Template and installed document

The template SHALL declare `alias`, `plugin` and optional `channels`, and SHALL NOT declare `hw_id`. The installed document SHALL hold every template member, SHALL add `hw_id` immediately after `alias`, and SHALL rewrite `plugin` to an absolute path. Member order and the value of every member setup does not rewrite SHALL be preserved, and the written document SHALL validate under the loader's rules.

#### Scenario: Template carries a hardware ID

- **WHEN** the template declares `hw_id`
- **THEN** setup fails as `config-invalid` with a hint that the board is chosen on the command line

#### Scenario: Plugin path becomes absolute

- **WHEN** the template declares `"plugin": "../plugins/lock/plugin.json"`
- **THEN** the installed document declares the same document as an absolute path that resolves from any working directory

#### Scenario: Channel overrides survive

- **WHEN** the template declares a `channels` entry overriding only `baud_rate`
- **THEN** the installed document holds that entry unchanged, in its original position

#### Scenario: Alias is malformed

- **WHEN** the template's `alias` is empty or contains ASCII whitespace
- **THEN** setup fails as `config-invalid` naming the template

### Requirement: A failed setup writes nothing

A setup that fails inside the process SHALL leave the set of files in the configuration directory unchanged. The target path SHALL never hold a partial document, and a process killed while writing SHALL leave at most one temporary file beside it, whose name SHALL NOT end in `.json` so the loaders never parse it, and which a run that reaches the write replaces.

#### Scenario: Plugin does not resolve

- **WHEN** the template's `plugin` path does not exist
- **THEN** setup fails and the configuration directory keeps exactly the files it had

#### Scenario: Interrupted before completion

- **WHEN** the process is killed while installing onto a hardware ID that had no file
- **THEN** no file exists at that path, and at most one temporary file whose name does not end in `.json` is left in the directory

### Requirement: Conflicts are refused, never resolved

Setup SHALL fail as `config-invalid`, naming both files, when the template's alias is already claimed by another hardware ID, because an alias is a name a person assigned to a board. It SHALL replace a file that declares the same hardware ID without treating it as a conflict, and SHALL skip a sibling that does not parse while prechecking.

#### Scenario: Alias belongs to another board

- **WHEN** another file already claims `lock-1` under a different `hw_id`
- **THEN** setup fails, names both files, and hints that the other file is removed when this board replaces it

#### Scenario: Same board, new template

- **WHEN** the hardware ID's own file exists with the same alias
- **THEN** setup replaces that file and exits `0`

#### Scenario: Broken sibling does not block

- **WHEN** another file in the directory is unparsable
- **THEN** setup skips it, installs the binding, and exits `0`

### Requirement: Setup output

With `--json`, setup SHALL print one object with exactly the string members `dut`, `hw_id` and `file`. Its default mode SHALL print those three values as text.

#### Scenario: JSON output

- **WHEN** `hand device setup --from devices/lock-1.json --device 05B8FFD649769855 --json` succeeds
- **THEN** stdout is one object `{"dut": "...", "hw_id": "...", "file": "..."}` and nothing else

#### Scenario: Default output

- **WHEN** the same install runs without `--json`
- **THEN** stdout carries the alias, the hardware ID and the path as readable text, not JSON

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

- **WHEN** a file written by `device setup` declares `alias`, `hw_id`, `plugin` and `channels`
- **THEN** discovery reports that DUT under its alias and ignores the two product-side members

#### Scenario: Plugin is unreachable

- **WHEN** a configured DUT references a plugin whose document cannot be read
- **THEN** discovery still reports that DUT instead of failing
