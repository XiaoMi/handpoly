## RENAMED Requirements

- FROM: `### Requirement: `plugin run` executes one board's script`
- TO: `### Requirement: hand call calls one function a board's script defines`
- FROM: `### Requirement: A local configuration the daemon cannot read fails the run`
- TO: `### Requirement: A local configuration the daemon cannot read fails the call`
- FROM: `### Requirement: The raw REPL carries the script and splits its reply`
- TO: `### Requirement: The raw REPL delivers the script when it is due and splits each reply`
- FROM: `### Requirement: A script's execution is bounded by one fixed budget`
- TO: `### Requirement: A call's exchanges share one fixed budget`
- FROM: `### Requirement: A raised script fails the command`
- TO: `### Requirement: A raised script or function fails the call`
- FROM: `### Requirement: The run reports the same facts in both modes`
- TO: `### Requirement: The call reports the same facts in both modes`
- FROM: `### Requirement: The run's failures keep their meaning`
- TO: `### Requirement: The call's failures keep their meaning`

## MODIFIED Requirements

### Requirement: hand call calls one function a board's script defines

`hand call <FUNCTION> --device <HW_ID> [--json]` SHALL call the function `<FUNCTION>` that one board's
plugin script defines, on that board's MicroPython REPL, through the daemon, which it starts when none
answers. It SHALL open no port itself, SHALL impose no deadline of its own, SHALL add no board
control-protocol method, and SHALL add no error kind.

#### Scenario: A run reaches the board through the daemon

- **WHEN** `hand call step --device 05B8FFD649769855` runs while no daemon is answering
- **THEN** it starts a daemon, sends one `device.run`, and opens no serial port in the CLI process

#### Scenario: A bad spelling fails before any endpoint

- **WHEN** `--device` is not 16 uppercase hexadecimal digits
- **THEN** the command is rejected by the argument parser before a daemon is started or a port is opened

### Requirement: The local script is the one the board's configuration names

The script SHALL be taken from the local configuration that addresses the board: the `*.json` file in the identity configuration directory (`${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`) whose parsed identity declares that `hw_id`. Its `plugin` member SHALL resolve against that file's directory, and the document's `script` SHALL resolve against the document's directory, as the document rules already state.

#### Scenario: The local document decides

- **WHEN** the board's file names a document whose script prints `local`, and the board's package holds a different script
- **THEN** the call reports `source: local` and prints `local`

#### Scenario: A file that claims no board does not decide

- **WHEN** the directory holds DUT files for other boards beside the one addressing this board
- **THEN** only the file addressing this board chooses the script, and none of the others is executed

### Requirement: A local configuration the daemon cannot read fails the call

A `*.json` file in the identity configuration directory that does not parse, or that reports an invalid `alias` or `hw_id`, SHALL fail the call as `config-invalid` naming it, because the daemon cannot know which board it addressed. Two files declaring one `hw_id` SHALL be refused as the identity rules already refuse them. The file that declares the board SHALL also pass the channel loader's `alias` and `channels` rules; a sibling's `channels` entries SHALL NOT decide the call.

#### Scenario: A file nobody can use

- **WHEN** a `*.json` file in the directory does not parse
- **THEN** the command fails as `config-invalid` naming that file, and nothing runs

#### Scenario: Two files claim one board

- **WHEN** two files in the directory each declare the same `hw_id`
- **THEN** the command fails as `config-invalid` naming both files, and nothing runs

### Requirement: Only an absence falls back to the board copy

The published copy SHALL be used only when no local file addresses the board, the file declares no `plugin` member, or the declared document or script does not exist. A file, document or script that exists but fails one of the rules a call applies SHALL fail the command as `config-invalid` naming it, and SHALL NOT fall back.

#### Scenario: No configuration at all

- **WHEN** the host has no file addressing the board
- **THEN** the script comes from the board's published package and the report says `source: board`

#### Scenario: A broken document is not replaced by an older copy

- **WHEN** the board's file names a document that exists but fails a document rule, and the board holds a script
- **THEN** the command fails as `config-invalid` naming the document, and nothing runs

### Requirement: The board copy is a section of the published package

When the fallback is used, the delivered script SHALL be the script section of `/product/plugin.pkg`, read over the session the daemon already holds and located with the same structural reader `plugin info` uses. An absent package, one that breaks a format rule, or one with no script section SHALL fail as `config-invalid`, hinting `hand device setup` when nothing is published.

#### Scenario: The section is executed, not the whole file

- **WHEN** the fallback reads a package whose script section is at offset 152 with length 87, and no matching digest is held
- **THEN** exactly those 87 bytes are sent to the REPL, and the manifest section is never sent

#### Scenario: Nothing is published

- **WHEN** the board stores no `/product/plugin.pkg` and the local configuration is absent
- **THEN** the command fails as `config-invalid` naming that path and hinting that `hand device setup --from <FILE> --device <hw_id>` publishes it

### Requirement: The raw REPL delivers the script when it is due and splits each reply

The daemon SHALL enter the board's raw REPL once per call, send the script between `Ctrl-A` and
`Ctrl-D` only when a delivery is due, then send `<FUNCTION>()`, and split each reply
`OK<stdout>\x04<stderr>\x04` at its delimiters, so what printed and what raised stay apart and stay
attributed to the delivery or the call. It SHALL leave the REPL at its friendly prompt afterwards,
and SHALL send no soft reset before or after the call.

#### Scenario: stdout and stderr stay apart

- **WHEN** a function prints `before` and then raises
- **THEN** `stdout` carries `before` and stderr carries the traceback, and neither contains the other

#### Scenario: The delivery's traceback is the script's

- **WHEN** the script raises while it is being delivered
- **THEN** the failure names the script and never the function, and no `<FUNCTION>()` expression is sent

#### Scenario: The board is not reset

- **WHEN** a call finishes
- **THEN** no `Ctrl-D` soft reset was sent outside the raw exchange, so objects the board held before the call are still there

### Requirement: A call's exchanges share one fixed budget

The turn's exchanges SHALL share one 5 s budget the daemon enforces, from sending the first bytes - the
script when a delivery is due, else the call - to receiving the last half of the final reply. On
expiry the daemon SHALL interrupt with `Ctrl-C`, drain within a fixed 1 s grace, and fail the command
as `channel-client-too-slow` naming the budget, whatever the drained reply holds. No flag SHALL
change the budget and no client-side deadline SHALL exist.

#### Scenario: A script that never returns

- **WHEN** a function loops forever and is interrupted, so its stderr carries a `KeyboardInterrupt` traceback
- **THEN** the command fails as `channel-client-too-slow`, not as `config-invalid`, and the port stays held by the daemon

#### Scenario: A delivery that never finishes

- **WHEN** the script loops while it is being delivered, so the call's expression is never sent
- **THEN** the command fails as `channel-client-too-slow` and no digest is recorded for that script

#### Scenario: A client clock does not decide

- **WHEN** a call is queued behind a long provision and then executes within its budget
- **THEN** the command waits for the whole queue and fails only if the turn itself outlives its 5 s

### Requirement: Reaching and leaving the raw mode is bounded

Entering the raw mode and leaving it SHALL each be bounded by 1 s, independently of the 5 s budget the
exchanges share; the raw mode SHALL be entered once per call. A raw prompt that does not arrive in
time SHALL fail the command as `channel-offline` and SHALL drop the REPL handle with its digest, so
the next call opens a fresh one and delivers the script again.

#### Scenario: A prompt that never arrives

- **WHEN** the REPL port opens but no raw prompt arrives within 1 s
- **THEN** the command fails as `channel-offline`, and a later call opens the port again instead of reusing the dead handle

### Requirement: A raised script or function fails the call

Non-empty stderr SHALL fail the call, when the budget did not expire first: the command SHALL exit
non-zero, SHALL print nothing on stdout, and SHALL report a structured `config-invalid` naming what
raised - the script's path for a failed delivery, the function for a failed call - carrying the
traceback up to the cap and saying when it was cut. An undefined name and a non-callable one are such
failures: their `NameError`/`TypeError` is the traceback. An empty stderr SHALL be the success signal.

#### Scenario: A traceback is reported as a failure

- **WHEN** the function raises `ValueError` and prints nothing before it
- **THEN** the exit status is non-zero, stdout is empty, and stderr carries one structured error naming the function and the traceback

#### Scenario: Printing a traceback-like line is not a failure

- **WHEN** a function prints `Traceback (most recent call last):` and finishes normally
- **THEN** the call succeeds with that line in `stdout` and an empty stderr

#### Scenario: A name the script does not define

- **WHEN** the function named on the command line is not defined by the delivered script
- **THEN** the command fails as `config-invalid` naming that function and carrying the board's `NameError`, and stdout stays empty

#### Scenario: A name bound to nothing callable

- **WHEN** the delivered script binds the called name to a value that is not callable
- **THEN** the command fails as `config-invalid` carrying the board's `TypeError`, and stdout stays empty

### Requirement: The call reports the same facts in both modes

With `--json` the command SHALL print one object with exactly `hw_id`, `function`, `source`,
`document`, `script`, `stdout`, `truncated` and `injected`; in text mode it SHALL print those eight
facts as `name: value` lines, `injected` always as `true` or `false`, with the capture after a
`stdout:` line.

#### Scenario: The JSON object's members are fixed

- **WHEN** a call succeeds with `--json`
- **THEN** stdout parses as one object carrying exactly those eight members, with `source` either `local` or `board` and `injected` a boolean

#### Scenario: Text mode prints the same facts

- **WHEN** the same call is repeated without `--json`
- **THEN** stdout carries the same eight facts as lines, with `injected: false` or `injected: true` printed and `truncated: false` when nothing was cut, and no JSON

### Requirement: Captured output is decoded and bounded

`stdout` SHALL be the call exchange's captured bytes decoded as UTF-8 with invalid sequences
replaced, since a JSON string cannot carry arbitrary bytes; the delivery exchange's output SHALL NOT
be reported. Captured stdout SHALL be capped at 1 MiB and `truncated` SHALL be true only when the cap
cut it. A call that also overran its 5 s budget SHALL fail rather than report a truncated success.

#### Scenario: Binary output is decoded lossily

- **WHEN** a function prints bytes that are not valid UTF-8
- **THEN** the call succeeds and `stdout` carries the UTF-8 reading with the invalid sequences replaced

#### Scenario: A runaway printer is capped

- **WHEN** a function prints more than 1 MiB and finishes inside its budget
- **THEN** the call succeeds with the first 1 MiB in `stdout` and `truncated: true`, and the REPL is still left usable

#### Scenario: The budget outranks the cap

- **WHEN** a function prints more than 1 MiB and is still printing when its budget expires
- **THEN** the call fails as `channel-client-too-slow` and reports no truncated success

#### Scenario: The delivery's output is not reported

- **WHEN** the script prints at delivery time and the function it defines prints nothing
- **THEN** the call succeeds with an empty `stdout` and `injected: true`

### Requirement: The call's failures keep their meaning

A selector naming a board that does not enumerate SHALL be `channel-not-found`, whether or not a
configuration claims it. A board that enumerates but reports no interface 0, a REPL port that cannot
be opened and an exchange that ends before both delimiters, when the budget did not expire first,
SHALL be `channel-offline`. A local fault, an absent or invalid package, a raised delivery and a
raised call SHALL be `config-invalid`. A daemon older than `device.run` SHALL be `ipc-unavailable`.

#### Scenario: A board with no REPL interface

- **WHEN** the board enumerates its control interface but no interface 0
- **THEN** the command fails as `channel-offline` naming the board and the missing interface, and no control exchange happens

#### Scenario: An older daemon

- **WHEN** the running daemon answers `unknown-method` for `device.run`
- **THEN** the command fails as `ipc-unavailable` naming `device.run` and hints at restarting the daemon

## ADDED Requirements

### Requirement: FUNCTION is a Python identifier

`<FUNCTION>` SHALL be a Python identifier matching `[A-Za-z_][A-Za-z0-9_]*`, screened by the argument
parser, which SHALL reject every other spelling before a daemon is started or a port is opened. Python
keywords SHALL NOT be screened on the host: a shape-valid keyword reaches the board and fails the call
as `config-invalid` carrying the board's traceback, so no Python-version table is kept here.

#### Scenario: A name that is not an identifier

- **WHEN** `<FUNCTION>` is empty, starts with a digit, or holds a space, a dash or a non-ASCII letter
- **THEN** the argument parser rejects the invocation, and no daemon is started and no port opened

#### Scenario: A keyword reaches the board

- **WHEN** `<FUNCTION>` is `for` and the board rejects the expression it is sent
- **THEN** the command fails as `config-invalid` with the board's `SyntaxError` traceback and an empty stdout

### Requirement: The script is delivered once per board session

The daemon SHALL keep, with the board's REPL handle, a digest of the script bytes its last successful
delivery injected. It SHALL deliver the script before calling when no digest is held or the bytes
differ, and SHALL skip the delivery when they agree, so the board's VM state survives between
commands. No digest SHALL be written to disk and none SHALL be checked against the board.

#### Scenario: The second call keeps the board's state

- **WHEN** a script defines a counter and a function that increments it, and that function is called twice in a row
- **THEN** the answers print `1` and then `2`, the first reports `injected: true` and the second `injected: false`, so the script ran once

#### Scenario: A changed script travels again

- **WHEN** the script's bytes change and the same function is called again
- **THEN** the script is delivered again, `injected: true` is reported, and the function comes from the new bytes

#### Scenario: The board copy and the local file are one script

- **WHEN** the next call's bytes are identical to the delivered ones but come from the board's package
- **THEN** nothing is delivered and the call reports `injected: false`

### Requirement: Only a successful delivery is recorded

A delivery SHALL be recorded as the session's digest only when its reply arrived inside the budget
with an empty stderr. A delivery that raised, expired or lost its delimiters SHALL record no digest,
so the next call delivers the script again. A changed script SHALL clear the digest before its
delivery is attempted; a dropped handle and an ended session SHALL clear it too. A raised call SHALL
keep the digest and the handle, whatever the traceback names.

#### Scenario: An injection that raises is delivered again

- **WHEN** the script raises while it is being delivered, and the next call follows after the script was fixed
- **THEN** that next call delivers the script again and records its digest

#### Scenario: A typo costs no reload

- **WHEN** a call fails because the named function is not defined, and the next call names a function the delivered script defines
- **THEN** the second call reports `injected: false` and runs against the state the delivery built

#### Scenario: An expired call keeps the delivery's digest

- **WHEN** the script is delivered successfully and the call that follows outlives the budget
- **THEN** the digest is recorded, and the next call reports `injected: false`

#### Scenario: A dropped handle forgets the script

- **WHEN** the delivery's exchange loses its delimiters
- **THEN** the handle and its digest are both gone, and the next call opens a fresh handle and delivers the script again
