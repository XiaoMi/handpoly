## ADDED Requirements

### Requirement: `plugin run` executes one board's script

`hand plugin run --device <HW_ID> [--json]` SHALL execute one board's plugin script over that board's MicroPython REPL, through the daemon, which it starts when none answers. It SHALL open no port itself, SHALL impose no deadline of its own, SHALL add no board control-protocol method, and SHALL add no error kind.

#### Scenario: A run reaches the board through the daemon

- **WHEN** `hand plugin run --device 05B8FFD649769855` runs while no daemon is answering
- **THEN** it starts a daemon, sends one `device.run`, and opens no serial port in the CLI process

#### Scenario: A bad spelling fails before any endpoint

- **WHEN** `--device` is not 16 uppercase hexadecimal digits
- **THEN** the command is rejected by the argument parser before a daemon is started or a port is opened

### Requirement: The local script is the one the board's configuration names

The script SHALL be taken from the local configuration that addresses the board: the `*.json` file in the identity configuration directory (`${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`) whose parsed identity declares that `hw_id`. Its `plugin` member SHALL resolve against that file's directory, and the document's `script` SHALL resolve against the document's directory, as the document rules already state.

#### Scenario: The local document decides

- **WHEN** the board's file names a document whose script prints `local`, and the board's package holds a different script
- **THEN** the run reports `source: local` and prints `local`

#### Scenario: A file that claims no board does not decide

- **WHEN** the directory holds DUT files for other boards beside the one addressing this board
- **THEN** only the file addressing this board chooses the script, and none of the others is run

### Requirement: A local configuration the daemon cannot read fails the run

A `*.json` file in the identity configuration directory that does not parse, or that reports an invalid `alias` or `hw_id`, SHALL fail the run as `config-invalid` naming it, because the daemon cannot know which board it addressed. Two files declaring one `hw_id` SHALL be refused as the identity rules already refuse them. The file that declares the board SHALL also pass the channel loader's `alias` and `channels` rules; a sibling's `channels` entries SHALL NOT decide the run.

#### Scenario: A file nobody can use

- **WHEN** a `*.json` file in the directory does not parse
- **THEN** the command fails as `config-invalid` naming that file, and nothing runs

#### Scenario: Two files claim one board

- **WHEN** two files in the directory each declare the same `hw_id`
- **THEN** the command fails as `config-invalid` naming both files, and nothing runs

### Requirement: Only an absence falls back to the board copy

The published copy SHALL be used only when no local file addresses the board, the file declares no `plugin` member, or the declared document or script does not exist. A file, document or script that exists but fails one of the rules a run applies SHALL fail the command as `config-invalid` naming it, and SHALL NOT fall back.

#### Scenario: No configuration at all

- **WHEN** the host has no file addressing the board
- **THEN** the script comes from the board's published package and the report says `source: board`

#### Scenario: A broken document is not replaced by an older copy

- **WHEN** the board's file names a document that exists but fails a document rule, and the board holds a script
- **THEN** the command fails as `config-invalid` naming the document, and nothing runs

### Requirement: The board copy is a section of the published package

When the fallback is used, the script SHALL be the script section of `/product/plugin.pkg`, read over the session the daemon already holds and located with the same structural reader `plugin info` uses. An absent package, one that breaks a format rule, or one with no script section SHALL fail as `config-invalid`, hinting `hand device provision` when nothing is published.

#### Scenario: The section is executed, not the whole file

- **WHEN** the fallback reads a package whose script section is at offset 152 with length 87
- **THEN** exactly those 87 bytes are sent to the REPL, and the manifest section is never sent

#### Scenario: Nothing is published

- **WHEN** the board stores no `/product/plugin.pkg` and the local configuration is absent
- **THEN** the command fails as `config-invalid` naming that path and hinting `hand device provision`

### Requirement: The raw REPL carries the script and splits its reply

The daemon SHALL send the script between `Ctrl-A` and `Ctrl-D` over the board's raw REPL, and SHALL split the reply `OK<stdout>\x04<stderr>\x04` at its delimiters, so what the script printed and what it raised are reported apart. It SHALL leave the REPL at its friendly prompt afterwards, and SHALL send no soft reset before or after the run.

#### Scenario: stdout and stderr stay apart

- **WHEN** a script prints `before` and then raises
- **THEN** `stdout` carries `before` and stderr carries the traceback, and neither contains the other

#### Scenario: The board is not reset

- **WHEN** a run finishes
- **THEN** no `Ctrl-D` soft reset was sent outside the raw exchange, so objects the board held before the run are still there

### Requirement: A script's execution is bounded by one fixed budget

The script's execution SHALL be bounded by one 5 s budget the daemon enforces, from sending the bytes to receiving both halves of the reply. On expiry the daemon SHALL interrupt the script with `Ctrl-C`, drain the reply within a fixed 1 s grace, and fail the command as `channel-client-too-slow` naming the budget, whatever the drained reply holds. No flag SHALL change the budget and no client-side deadline SHALL exist.

#### Scenario: A script that never returns

- **WHEN** a script loops forever and is interrupted, so its stderr carries a `KeyboardInterrupt` traceback
- **THEN** the run fails as `channel-client-too-slow`, not as `config-invalid`, and the port stays held by the daemon

#### Scenario: A client clock does not decide

- **WHEN** a run is queued behind a long provision and then executes within its budget
- **THEN** the command waits for the whole queue and fails only if the script itself outlives its 5 s

### Requirement: Reaching and leaving the raw mode is bounded

Entering the raw mode and leaving it SHALL each be bounded by 1 s, independent of the 5 s execution budget. A raw prompt that does not arrive in time SHALL fail the command as `channel-offline` and SHALL drop the REPL handle, so the next run opens a fresh one.

#### Scenario: A prompt that never arrives

- **WHEN** the REPL port opens but no raw prompt arrives within 1 s
- **THEN** the command fails as `channel-offline`, and a later run opens the port again instead of reusing the dead handle

### Requirement: A raised script fails the command

Non-empty stderr SHALL fail the run, when the budget did not expire first: the command SHALL exit non-zero, SHALL print nothing on stdout, and SHALL report a structured `config-invalid` whose message names the source the script came from and carries the traceback up to the cap, saying when it was cut. An empty stderr SHALL be the success signal, whatever stdout contains.

#### Scenario: A traceback is reported as a failure

- **WHEN** the script raises `ValueError` and prints nothing before it
- **THEN** the exit status is non-zero, stdout is empty, and stderr carries one structured error naming the script and the traceback

#### Scenario: Printing a traceback-like line is not a failure

- **WHEN** a script prints `Traceback (most recent call last):` and finishes normally
- **THEN** the run succeeds with that line in `stdout` and an empty stderr

### Requirement: The run reports the same facts in both modes

With `--json` the command SHALL print one object with exactly `hw_id`, `source`, `document`, `script`, `stdout` and `truncated`; in text mode it SHALL print those facts as `name: value` lines with the script's output after a `stdout:` line.

#### Scenario: The JSON object's members are fixed

- **WHEN** a run succeeds with `--json`
- **THEN** stdout parses as one object carrying exactly those six members, with `source` either `local` or `board`

#### Scenario: Text mode prints the same facts

- **WHEN** the same run is repeated without `--json`
- **THEN** stdout carries the same six facts as lines, with `truncated: false` when nothing was cut, and no JSON

### Requirement: Captured output is decoded and bounded

`stdout` SHALL be the captured bytes decoded as UTF-8 with invalid sequences replaced, since a JSON string cannot carry arbitrary bytes. Captured stdout SHALL be capped at 1 MiB and `truncated` SHALL be true only when the cap cut it. A run that also overran its 5 s budget SHALL fail rather than report a truncated success.

#### Scenario: Binary output is decoded lossily

- **WHEN** a script prints bytes that are not valid UTF-8
- **THEN** the run succeeds and `stdout` carries the UTF-8 reading with the invalid sequences replaced

#### Scenario: A runaway printer is capped

- **WHEN** a script prints more than 1 MiB and finishes inside its budget
- **THEN** the run succeeds with the first 1 MiB in `stdout` and `truncated: true`, and the REPL is still left usable

#### Scenario: The budget outranks the cap

- **WHEN** a script prints more than 1 MiB and is still printing when its budget expires
- **THEN** the run fails as `channel-client-too-slow` and reports no truncated success

### Requirement: The run's failures keep their meaning

A selector naming a board that does not enumerate SHALL be `channel-not-found`, whether or not a configuration claims it. A board that enumerates but reports no interface 0, a REPL port that cannot be opened and an exchange that ends before both delimiters, when the budget did not expire first, SHALL be `channel-offline`. A local fault, an absent or invalid board package and a raised script SHALL be `config-invalid`. A daemon older than `device.run` SHALL be `ipc-unavailable` naming the method.

#### Scenario: A board with no REPL interface

- **WHEN** the board enumerates its control interface but no interface 0
- **THEN** the command fails as `channel-offline` naming the board and the missing interface, and no control exchange happens

#### Scenario: An older daemon

- **WHEN** the running daemon answers `unknown-method` for `device.run`
- **THEN** the command fails as `ipc-unavailable` naming `device.run` and hints at restarting the daemon
