## MODIFIED Requirements

### Requirement: hand call calls one function a board's script defines

`hand call <FUNCTION> [--device <DEVICE>] [--json]` SHALL call the function `<FUNCTION>` that one
board's plugin script defines, on that board's MicroPython REPL, through the daemon, which it starts
when none answers. `DEVICE` SHALL name a configured alias or a 16-digit `hw_id`; without it the daemon
SHALL take the bench's only board. It SHALL open no port itself, impose no deadline of its own, add no
board control-protocol method, and add no error kind.

#### Scenario: A run reaches the board through the daemon

- **WHEN** `hand call step --device 05B8FFD649769855` runs while no daemon is answering
- **THEN** it starts a daemon, sends one `device.run`, and opens no serial port in the CLI process

#### Scenario: A bad spelling fails before any endpoint

- **WHEN** `--device` is an empty string
- **THEN** the command is rejected by the argument parser before a daemon is started or a port is opened

## ADDED Requirements

### Requirement: A call selects its board by alias, hw_id or the only board

The daemon SHALL resolve the call's selector in the one bench read the request takes: a configured
alias first, an enumerated `hw_id` second. Without a selector it SHALL take the board when exactly one
control port enumerates, and SHALL NOT count a configured board that is absent. The answer SHALL carry
the resolved board's `hw_id`.

#### Scenario: An alias selects its board

- **WHEN** a DUT file declares `alias: front-lock` for the attached board and `hand call step --device front-lock --json` runs
- **THEN** the call runs on that board and the report carries its `hw_id`

#### Scenario: A hardware ID selects its board

- **WHEN** `hand call step --device 05B8FFD649769855 --json` runs
- **THEN** the call runs on that board, exactly as the alias spelling does

#### Scenario: An alias wins over another board's hw_id

- **WHEN** the selector equals one board's alias and another enumerated board's `hw_id`
- **THEN** the board the alias claims is called, and the other board is not

#### Scenario: The only board answers a call without a selector

- **WHEN** exactly one control port enumerates and `hand call step` runs with no `--device`
- **THEN** the call runs on that board and reports its `hw_id`

#### Scenario: An absent configured board does not decide

- **WHEN** one DUT file claims a board that is not attached and one unconfigured board enumerates
- **THEN** the enumerated board answers the call without `--device`, and its script comes from its package

### Requirement: A selection that names no single board uses an existing kind

A selector that matches no configured alias and no enumerated `hw_id`, and a bench with no control
port, SHALL fail as `channel-not-found`. Without a selector, more than one control port SHALL fail as
`channel-attribution-ambiguous` naming the candidate DUTs. Each failure SHALL hint the command step
that names one board, SHALL add no error kind, and SHALL leave every board uncalled.

#### Scenario: Two boards fail without a selector

- **WHEN** two control ports enumerate and `hand call step` runs with no `--device`
- **THEN** it fails as `channel-attribution-ambiguous` naming both DUTs and hinting `--device`, and neither board is called

#### Scenario: An empty bench fails without a selector

- **WHEN** no control port enumerates and `hand call step` runs with no `--device`
- **THEN** it fails as `channel-not-found` hinting `--device`, prints nothing on stdout, and exits non-zero

#### Scenario: A selector that names nothing is refused

- **WHEN** `--device` spells neither a configured alias nor an enumerated `hw_id`
- **THEN** it fails as `channel-not-found` naming the spelling and hinting both accepted forms, and no board is called

#### Scenario: An alias to an absent board is refused

- **WHEN** `--device` names a configured alias whose board does not enumerate
- **THEN** it fails as `channel-not-found` naming the alias and the board, and no port is opened
