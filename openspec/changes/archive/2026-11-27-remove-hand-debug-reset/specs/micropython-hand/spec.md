# Spec Delta

## MODIFIED Requirements

### Requirement: Debug line function select
`hand.debug` SHALL expose exactly `select` and `state`. `select(state)` SHALL
accept exactly `swd` and `uart`; any other argument SHALL raise `ValueError` and
change nothing. `state()` SHALL return `swd` or `uart`. What the two functions
mean, and when a selection is refused, is defined by the `swd-uart-mode`
capability.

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

#### Scenario: Reset names are gone
- **WHEN** a REPL script evaluates `hand.debug.reset`,
  `hand.debug.reset_hold` or `hand.debug.reset_release`
- **THEN** an `AttributeError` is raised each time

## REMOVED Requirements

### Requirement: Target reset line control
**Reason**: Target reset belongs to the SWD protocol, not to a script-driven
GPIO path. The CMSIS-DAP side already never drives the nRESET line, and a
debug host resets the DUT through protocol mechanisms that need no wire
(SYSRESETREQ, SWD line reset), or by cycling a power rail. A named reset
button on the REPL only invites accidental resets from product plugins.
**Migration**: Scripts reset the DUT through their debug session or with
`hand.power`. The pad itself stays reachable to experiments via `machine.Pin`
on GPIO19, exactly as before; the `micropython-machine` capability is
unchanged.

### Requirement: Target reset is independent of the line function
**Reason**: Removed together with the reset methods it governs; there are no
target reset functions left to be line-function-independent.
**Migration**: None. `hand.debug.select` and `hand.debug.state` keep their
`swd-uart-mode` semantics in both line functions.
