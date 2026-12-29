# Spec Delta

## MODIFIED Requirements

### Requirement: Target reset line control
`hand.debug` SHALL expose exactly `reset`, `reset_hold`, `reset_release`,
`select` and `state`.
`reset_hold()` SHALL drive the target reset line low and `reset_release()`
SHALL drive it high. `reset()` SHALL hold the line low for at least 1 ms and
then drive it high. Each SHALL take effect before returning.

#### Scenario: Reset pulse
- **WHEN** a REPL script evaluates `hand.debug.reset()`
- **THEN** the target reset line is low for at least 1 ms and is high when the
  call returns

#### Scenario: Reset held and released
- **WHEN** a REPL script evaluates `hand.debug.reset_hold()`, runs for a while,
  and then evaluates `hand.debug.reset_release()`
- **THEN** the target reset line stays low until the release and is high
  afterwards

## ADDED Requirements

### Requirement: Debug line function select
`hand.debug` SHALL also expose exactly `select` and `state`. `select(state)`
SHALL accept exactly `swd` and `uart`; any other argument SHALL raise
`ValueError` and change nothing. `state()` SHALL return `swd` or `uart`. What
the two functions mean, and when a selection is refused, is defined by the
`swd-uart-mode` capability.

#### Scenario: Both names resolve
- **WHEN** a REPL script evaluates `hand.debug.select` and
  `hand.debug.state`
- **THEN** both resolve without error

#### Scenario: Unknown function is refused
- **WHEN** a REPL script evaluates `hand.debug.select("jtag")`
- **THEN** a `ValueError` is raised and `hand.debug.state()` is unchanged

#### Scenario: Nothing else is exposed
- **WHEN** a REPL script evaluates `hand.debug.uart`
- **THEN** an `AttributeError` is raised

### Requirement: Target reset is independent of the line function
The target reset functions SHALL behave the same in both line functions.

#### Scenario: Reset while the lines are lent
- **WHEN** the function is `uart` and a REPL script evaluates
  `hand.debug.reset()`
- **THEN** the target reset line is low for at least 1 ms and is high when the
  call returns, and the serial function is unchanged
