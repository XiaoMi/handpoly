# Spec Delta

## ADDED Requirements

### Requirement: `device dump` reads the published package into a local directory

`hand device dump --to <DIR> [--device <DEVICE>] [--force] [--json]` SHALL read
`/product/plugin.pkg` from one board through the daemon's control session,
starting a daemon when none answers, and write the manifest bytes unchanged to
`<DIR>/plugin.json` and the script bytes unchanged to `<DIR>/<script>`, creating
`<DIR>` and the script's parent directories when absent. It SHALL open no port
itself and set no deadline of its own.

#### Scenario: `--to` is required

- **WHEN** the command runs without `--to`
- **THEN** the argument parser rejects the invocation before any work starts

#### Scenario: `--to` is empty or blank

- **WHEN** `--to` is given an empty value or one made only of ASCII whitespace
- **THEN** the argument parser rejects the invocation before any work starts, so no file is ever written into the working directory

#### Scenario: A package becomes two files

- **WHEN** the board's `/product/plugin.pkg` is the canonical package and `hand device dump --to out --json` runs
- **THEN** the command exits `0`, `out/plugin.json` holds the canonical document's bytes and `out/actions.py` the canonical script's bytes

#### Scenario: A nested script gets its directory

- **WHEN** the manifest declares `script` `bin/actions.py`
- **THEN** `out/bin/` is created and the script is written at `out/bin/actions.py`

#### Scenario: The board is only read

- **WHEN** the command runs
- **THEN** exactly one `device.read` for `/product/plugin.pkg` crosses the wire, no `device.provision` and no `device.run` is sent, and the stored bytes are unchanged

### Requirement: `device dump` checks `--to` before any daemon is asked

When `--to` names an existing path that is not a directory, the command SHALL fail
as `config-invalid` naming that path before any endpoint is resolved, any daemon is
started or any request is sent, and stdout SHALL stay empty.

#### Scenario: `--to` is a regular file

- **WHEN** `--to` names an existing regular file
- **THEN** the command exits non-zero, stderr carries `config-invalid` naming that file, and no request crosses the wire

### Requirement: A dump decides everything before it writes

After the read, the command SHALL validate the package in memory before creating
`<DIR>` or writing any file: the bytes as a version 1 package by the format rules
`product-plugin` states, the manifest by every document rule that needs no script
on disk, and the script section as UTF-8 text. A refusal SHALL fail as
`config-invalid` naming `/product/plugin.pkg` and the rule, create no directory,
write nothing and leave stdout empty.

#### Scenario: A document rule is refused

- **WHEN** the manifest breaks a rule that needs no script on disk, such as declaring `model` twice in one object, a malformed `model` or an unknown channel
- **THEN** the command fails as `config-invalid` naming the package and the broken rule, `<DIR>` is not created, and stdout is empty

#### Scenario: The script is not text

- **WHEN** the script section's bytes are not valid UTF-8
- **THEN** the command fails as `config-invalid` naming the package, and nothing is written

#### Scenario: A broken package is refused

- **WHEN** the stored bytes break any format rule `product-plugin` states
- **THEN** the command fails as `config-invalid` naming the package and the first rule that broke, and nothing is written

### Requirement: The script stays inside the dump directory

The manifest's `script` SHALL be a relative path whose every component is an
ordinary name, and its last component SHALL NOT be `plugin.json`, compared
without regard to ASCII case, so the script can never overwrite the dump's
manifest. Any other `script` SHALL fail as `config-invalid` naming the declared
value, write nothing and leave stdout empty. A shared script outside the
document's directory therefore cannot be exported; it stays legal to declare.

#### Scenario: A parent reference is refused

- **WHEN** the manifest declares `script` `../shared/actions.py`
- **THEN** the command fails as `config-invalid` naming `../shared/actions.py`, and `<DIR>` is not created

#### Scenario: The manifest's own name is refused

- **WHEN** the manifest declares `script` `Plugin.json`
- **THEN** the command fails as `config-invalid` naming that `script`, and nothing is written

#### Scenario: A nested path is accepted

- **WHEN** the manifest declares `script` `bin/actions.py`
- **THEN** the command succeeds and reports `script` as `<DIR>/bin/actions.py`

### Requirement: A dump does not overwrite without `--force`

Without `--force`, an existing `<DIR>/plugin.json` or an existing target script
SHALL fail the command as `config-invalid` naming that file and hinting at
`--force`, and SHALL leave every existing file unchanged. With `--force` both
files SHALL be replaced. The script SHALL be written first and `plugin.json` last,
each in one write with no temporary file; a write that fails SHALL be
`config-invalid` naming the path and the error.

#### Scenario: An existing manifest is kept

- **WHEN** `<DIR>/plugin.json` exists and `--force` is not given
- **THEN** the command fails as `config-invalid` naming that file with a `--force` hint, the file's bytes are unchanged, and no script is written

#### Scenario: `--force` replaces both files

- **WHEN** both files exist and `--force` is given
- **THEN** the command exits `0` and both files hold the package's bytes

#### Scenario: The manifest is written last

- **WHEN** the script is written and the manifest cannot be written
- **THEN** the command fails as `config-invalid` naming `<DIR>/plugin.json`, the complete script file stays, and no temporary file is left

### Requirement: The dump is byte-for-byte

The two files SHALL be the package's own section bytes: no member re-ordered,
re-formatted or re-encoded, and no newline added or removed. The package
`hand plugin check` builds from `<DIR>/plugin.json` SHALL equal the board's
`/product/plugin.pkg` byte for byte.

#### Scenario: The check reproduces the board's file

- **WHEN** the command succeeds on the canonical package and `hand plugin check <DIR>/plugin.json --json` runs
- **THEN** the check exits `0`, reports `total_bytes` equal to the dump's `size`, and the package it builds equals the board's bytes exactly

#### Scenario: An unformatted document survives

- **WHEN** the manifest carries indentation and a trailing newline, as the canonical one does
- **THEN** `<DIR>/plugin.json` holds those exact bytes rather than a re-rendered document

### Requirement: Dump output

With `--json`, the command SHALL print one object with exactly the string members
`hw_id`, `path`, `directory`, `document` and `script` and the integer member
`size`, in that order: the board the daemon resolved, `/product/plugin.pkg`, the
absolute `--to`, `<DIR>/plugin.json`, the absolute script path and the package's
byte length. The default mode SHALL print the same six facts as indented text.
Nothing SHALL be printed before both files are written.

#### Scenario: JSON output

- **WHEN** `hand device dump --to out --device 05B8FFD649769855 --json` succeeds on the canonical package
- **THEN** stdout is one object `{"hw_id": "05B8FFD649769855", "path": "/product/plugin.pkg", "directory": "<out>", "document": "<out>/plugin.json", "script": "<out>/actions.py", "size": 239}` with every path absolute, and nothing else

#### Scenario: Default output

- **WHEN** the same dump runs without `--json`
- **THEN** stdout carries the same six values as indented `name: value` lines, not JSON

#### Scenario: A failure prints nothing

- **WHEN** any step fails
- **THEN** stdout stays empty and the object is never partially printed

### Requirement: A dump selects its board by alias, hw_id or the only board

`--device` SHALL be forwarded as typed, rejected only when empty, and resolved by
the daemon by the rule `hand call`'s selection states: a configured alias first,
an enumerated `hw_id` second, and absent it the bench's only board. A selector
naming nothing SHALL be `channel-not-found`, and several boards without a selector
SHALL be `channel-attribution-ambiguous`; both SHALL leave the board unread.

#### Scenario: An alias selects its board

- **WHEN** a DUT file claims `front-lock` for the attached board and `hand device dump --to out --device front-lock --json` runs
- **THEN** the package is read from that board and `hw_id` is that board's hardware ID

#### Scenario: The only board answers without a selector

- **WHEN** exactly one control port enumerates and `hand device dump --to out` runs with no `--device`
- **THEN** the package is read from that board and `hw_id` names it

#### Scenario: A selector that names nothing is refused

- **WHEN** `--device` spells neither a configured alias nor an enumerated `hw_id`
- **THEN** the command fails as `channel-not-found` naming the spelling, nothing is written, and stdout is empty

### Requirement: Dump failures keep their meaning

A failure SHALL exit non-zero, print nothing on stdout, and keep the kind the
daemon decided or `config-invalid` for a host-side refusal; no kind is added. A
board that stores no `/product/plugin.pkg` SHALL be `config-invalid` naming the
path and hinting `hand device setup --from <FILE> --device <hw_id>` as the command
that publishes it. A board that cannot be read SHALL be `channel-offline`.

#### Scenario: Nothing is published

- **WHEN** the board stores no `/product/plugin.pkg` and answers `path-unknown`
- **THEN** the command fails as `config-invalid`, names that path, hints `hand device setup --from <FILE> --device <hw_id>`, creates no directory, prints nothing on stdout, and exits non-zero

#### Scenario: The board cannot be read

- **WHEN** the selected board's control port cannot be opened or the exchange fails without a board answer
- **THEN** the command fails as `channel-offline` naming the board, and nothing is written
