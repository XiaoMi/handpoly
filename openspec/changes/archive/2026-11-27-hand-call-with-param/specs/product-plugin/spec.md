# Spec Delta

## MODIFIED Requirements

### Requirement: hand call calls one function a board's script defines

`hand call <FUNCTION> [ARGS]... [--device <DEVICE>] [--json]` SHALL call the selected board's resolved
script through the daemon's MicroPython REPL session, starting a daemon when needed.
`DEVICE` SHALL select an enumerated 16-digit `hw_id`, never a model or host alias; without
it the bench's only board SHALL be selected. The CLI SHALL carry its absolute `cwd` and any
parsed positional `args` in `device.run`, open no serial port, impose no deadline of its own
and add no board method or error kind.

#### Scenario: A run reaches the board through the daemon

- **WHEN** `hand call step --device 05B8FFD649769855` runs while no daemon answers
- **THEN** it starts a daemon, sends one `device.run` with the requesting cwd and no `args` member, and opens no CLI serial port

#### Scenario: Positional arguments travel in device.run

- **WHEN** `hand call set_relay 1 true --device 05B8FFD649769855` runs
- **THEN** it sends one `device.run` carrying `args: [1, true]` in positional order and reports the eight-member call result with `function: "set_relay"`

#### Scenario: A bad spelling fails before any endpoint

- **WHEN** `--device` is an empty string
- **THEN** the argument parser rejects it before daemon startup or a port is opened

### Requirement: The raw REPL delivers the script when it is due and splits each reply

The daemon SHALL enter the board's raw REPL once per call. When a delivery is due it SHALL first send
one empty `Ctrl-D` and wait for the raw prompt the reset prints, then send the script and `Ctrl-D`.
It SHALL then send `<FUNCTION>(<ARGS>)` (or `<FUNCTION>()` when no arguments are given) and split each reply `OK<stdout>\x04<stderr>\x04` at its delimiters,
so what printed and what raised stay apart and attributed to the delivery or the call. It SHALL leave
the REPL at its friendly prompt afterwards.

#### Scenario: stdout and stderr stay apart

- **WHEN** a function prints `before` and then raises
- **THEN** `stdout` carries `before` and stderr carries the traceback, and neither contains the other

#### Scenario: The delivery's traceback is the script's

- **WHEN** the script raises while it is being delivered
- **THEN** the failure names the script and never the function, and no `<FUNCTION>()` expression is sent

#### Scenario: The board is not reset

- **WHEN** a call delivers no script because the held digest matches its bytes
- **THEN** no empty `Ctrl-D` is sent, so objects the board held before the call are still there

#### Scenario: The reset precedes the script

- **WHEN** a call delivers a script
- **THEN** the bytes written are `Ctrl-A`, the empty `Ctrl-D` the reset needs, the script's bytes and `Ctrl-D`, the call expression and `Ctrl-D`, in that order

### Requirement: The call's failures keep their meaning

A selector naming a board that does not enumerate SHALL be `channel-not-found`, whether or not a
configuration claims it. A board that enumerates but reports no interface 0, a REPL port that cannot
be opened and an exchange that ends before both delimiters, when the budget did not expire first,
SHALL be `channel-offline`. A local fault, an absent or invalid package, a raised delivery and a
raised call SHALL be `config-invalid`. A daemon older than `device.run`, or one that refuses `args`
on `device.run` as an unknown parameter, SHALL be `ipc-unavailable`.

#### Scenario: A board with no REPL interface

- **WHEN** the board enumerates its control interface but no interface 0
- **THEN** the command fails as `channel-offline` naming the board and the missing interface, and no control exchange happens

#### Scenario: An older daemon

- **WHEN** the running daemon answers `unknown-method` for `device.run`
- **THEN** the command fails as `ipc-unavailable` naming `device.run` and hints at restarting the daemon

#### Scenario: A daemon that predates call arguments

- **WHEN** `hand call` sends non-empty `args` and the running daemon answers `invalid-request`
- **THEN** the command fails as `ipc-unavailable` naming `device.run` and hints at restarting the daemon

## ADDED Requirements

### Requirement: Call arguments follow the frozen scalar ladder

Each positional `<ARG>` SHALL be classified in order before any daemon is contacted: `true`/`True` as `true`; `false`/`False` as `false`; `null`/`None` as `null`; a leading `"` as a JSON string literal (or exit status `2` when malformed); `0x` with 1..16 hex digits fitting `i64` as an integer; a JSON integer without leading zero fitting `i64` as an integer; a finite JSON float as a float; and any other text as a string. Keyword arguments (`key=value`) are deferred.

#### Scenario: Booleans and null match JSON and Python spellings

- **WHEN** `<ARGS>` are `true True false False null None TRUE yes`
- **THEN** the first six parse as `true`, `true`, `false`, `false`, `null`, `null`, and `TRUE` and `yes` parse as strings `"TRUE"` and `"yes"`

#### Scenario: Integers and unsigned hex fit i64 while leading zeros stay strings

- **WHEN** `<ARGS>` are `0 42 -5 0x10 0x7fffffffffffffff 007 05B8FFD649769855 +5 1_000 0X10 0b10 9223372036854775808`
- **THEN** `0`, `42`, `-5`, `0x10` (`16`) and `0x7fffffffffffffff` (`9223372036854775807`) parse as integers, and the remaining seven parse as strings verbatim

#### Scenario: Finite JSON floats parse as floats and non-finite or partial dots stay strings

- **WHEN** `<ARGS>` are `3.3 -0.25 1e3 .5 1. 1e400 nan inf`
- **THEN** `3.3`, `-0.25` and `1e3` (`1000.0`) parse as floats, and `.5`, `1.`, `1e400`, `nan` and `inf` parse as strings verbatim

#### Scenario: Quoted JSON strings force string typing and barewords with equals stay strings

- **WHEN** `<ARGS>` are `"\"100\""` `"\"true\""` `"\"007\""` `dfu` `mode=dfu`
- **THEN** all five parse as strings `"100"`, `"true"`, `"007"`, `"dfu"` and `"mode=dfu"`

#### Scenario: A malformed leading quote fails before any daemon

- **WHEN** an `<ARG>` starts with `"` but is not a single valid JSON string literal, such as `"unterminated`, `"bad\escape"` or `"a"b`
- **THEN** the argument parser rejects the invocation with exit status `2` before any daemon is started or contacted

### Requirement: Negative numbers and hyphenated strings follow parser rules

`hand call` SHALL accept negative decimal integers and floats (such as `-5` and `-0.25`) as positional arguments without `--`, while rejecting unknown flags before `--` with exit status `2`. Arguments after `--` SHALL be accepted as positional arguments even when they start with `-` and SHALL still pass through the scalar ladder.

#### Scenario: Negative decimal numbers need no separator

- **WHEN** `hand call calibrate -5 -0.25` runs
- **THEN** the parser accepts both arguments without `--` and sends `args: [-5, -0.25]`

#### Scenario: Unknown flags before the separator are rejected

- **WHEN** `hand call step --unknown` or `hand call step -x` runs without `--`
- **THEN** the argument parser rejects the invocation with exit status `2` before contacting any daemon

#### Scenario: Hyphenated strings and negative exponents pass after the separator

- **WHEN** `hand call send_flag -- --device -v -1e-3` runs
- **THEN** `--device` and `-v` parse as strings `"--device"` and `"-v"`, and `-1e-3` parses as float `-0.001`

### Requirement: Call arguments are rendered as safe Python literals

The daemon SHALL never interpolate raw caller text into the REPL call expression. It SHALL render each typed `device.run` argument into a deterministic Python literal (`None`, `True`, `False`, base-10 integer, finite float with `.` or `e`, or single-quoted string `'...'` escaping `\`, `'` and control bytes `0x00`..`0x1F` and `0x7F` as ASCII escapes) and send `<FUNCTION>(<arg1>, <arg2>, ...)`.

#### Scenario: Mixed scalar arguments render in positional order

- **WHEN** `device.run` carries `function: "configure"` and `args: [1, true, -0.5, null, "dfu"]`
- **THEN** the daemon sends `configure(1, True, -0.5, None, 'dfu')` followed by `Ctrl-D` on the board's raw REPL

#### Scenario: Quotes and raw-REPL control bytes in string arguments are escaped

- **WHEN** `device.run` carries `function: "echo"` and a string argument containing `'`, `\`, `\n`, `\x03` (`Ctrl-C`) and `\x04` (`Ctrl-D`)
- **THEN** the daemon sends those characters as `\'`, `\\`, `\n`, `\x03` and `\x04` inside `'...'`, so no raw delimiter or interrupt byte is written to the REPL stream and no code injection occurs

#### Scenario: Argument mismatch raises on the board and keeps the digest

- **WHEN** `hand call step 1 2` calls a function defined as `def step(a):`
- **THEN** the call fails as `config-invalid` naming `step` and carrying the board's `TypeError` traceback, stdout stays empty, and the session keeps its delivered script digest
