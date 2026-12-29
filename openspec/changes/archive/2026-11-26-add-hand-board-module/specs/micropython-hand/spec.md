# Spec Delta

## Purpose

Define the `hand` module exposed to plugin scripts on the MicroPython REPL:
named control of the board's power rails, target reset line, UART mux groups
and USB mux, so product plugins never handle board pin numbers.

## ADDED Requirements

### Requirement: hand module availability
The MicroPython environment SHALL provide an importable module named `hand`
whose `__name__` is `hand`. Besides `__name__`, the module's own API SHALL
expose exactly `power`, `debug`, `uart_mux` and `usb_mux`; accessing any
unprovided API name SHALL raise `AttributeError`.

Exposed-name lists in this capability SHALL cover only module- or
resource-provided API names; interpreter attributes SHALL retain normal
behavior and SHALL NOT count as API names.

#### Scenario: Module imports in the REPL
- **WHEN** a REPL session evaluates `import hand` and then `hand.__name__`
- **THEN** the import succeeds and evaluates to `hand`

#### Scenario: Board functions resolve
- **WHEN** a REPL script evaluates `hand.power`, `hand.debug`, `hand.uart_mux`
  and `hand.usb_mux`
- **THEN** all four resolve without error

#### Scenario: Unprovided names are absent
- **WHEN** a REPL script evaluates `hand.adc` or `hand.led`
- **THEN** an `AttributeError` is raised

#### Scenario: Interpreter attributes retain normal behavior
- **WHEN** a REPL script evaluates `hand.__dict__` and `hand.__class__`
- **THEN** both retain their normal interpreter behavior and do not add
  board-control API names to the module

### Requirement: Power rail switching by name
`hand.power` SHALL expose exactly `rail` and `all_off`. `hand.power.rail(name)`
SHALL accept exactly the rail names `1v8`, `3v3`, `5v`, `12v`, `dc1`, `dc2` and
`dc3`, and return a switch object exposing exactly `on`, `off` and `state`.
`on()` SHALL enable that rail's switch and `off()` SHALL disable it, each
before returning. Any other argument SHALL raise `ValueError` and switch
nothing.

#### Scenario: Rail enabled by name
- **WHEN** a REPL script evaluates `hand.power.rail("3v3").on()`
- **THEN** the 3.3 V output is enabled

#### Scenario: Rail disabled by name
- **WHEN** a REPL script evaluates `hand.power.rail("3v3").off()`
- **THEN** the 3.3 V output is disabled

#### Scenario: The 5 V rail carries the Type-C output
- **WHEN** a REPL script evaluates `hand.power.rail("5v").on()`
- **THEN** the 5 V output and the controlled Type-C power output are both
  enabled, because they share one switch

#### Scenario: Unknown rail name
- **WHEN** a REPL script evaluates `hand.power.rail("3v")`
- **THEN** a `ValueError` is raised and no rail changes

#### Scenario: Rail name is not a string
- **WHEN** a REPL script evaluates `hand.power.rail(3)`
- **THEN** a `ValueError` is raised and no rail changes

### Requirement: Power rail state query
`state()` on a rail switch SHALL report whether that rail's switch is enabled,
as `True` or `False`. It SHALL NOT report the presence of a voltage at the
output.

#### Scenario: Disabled rail reads false
- **WHEN** a rail's switch is disabled and a REPL script evaluates its
  `state()`
- **THEN** the result is `False`

#### Scenario: State follows the switch
- **WHEN** a REPL script calls `on()` then `state()`, and afterwards `off()`
  then `state()`
- **THEN** the results are `True` and then `False`

### Requirement: All rails off
`hand.power.all_off()` SHALL disable the switches of all seven rails before
returning.

#### Scenario: Everything is switched off
- **WHEN** several rails are enabled and a REPL script evaluates
  `hand.power.all_off()`
- **THEN** every rail's `state()` is `False`

### Requirement: Target reset line control
`hand.debug` SHALL expose exactly `reset`, `reset_hold` and `reset_release`.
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

### Requirement: UART mux group addressing
`hand.uart_mux[n]` SHALL address UART mux group `n` for the integers `1` and
`2`, each exposing exactly `select` and `state`. Any other index SHALL raise
`IndexError`, and assigning to `hand.uart_mux[n]` SHALL raise `TypeError`.

#### Scenario: Both groups resolve
- **WHEN** a REPL script evaluates `hand.uart_mux[1]` and `hand.uart_mux[2]`
- **THEN** both resolve without error

#### Scenario: No third group
- **WHEN** a REPL script evaluates `hand.uart_mux[3]`
- **THEN** an `IndexError` is raised

#### Scenario: Groups are read-only
- **WHEN** a REPL script evaluates `hand.uart_mux[1] = None`
- **THEN** a `TypeError` is raised and the mux is unchanged

### Requirement: UART mux group select
`select(state)` on a UART mux group SHALL accept exactly `host` and
`external`. `host` SHALL connect the group's product-side serial lines to the
host serial port, with SEL1 high and SEL2 low. `external` SHALL connect them to
the group's product-internal serial lines, with SEL1 low and SEL2 high. Any
other argument SHALL raise `ValueError` and leave both pins unchanged.

#### Scenario: Group connected to the host
- **WHEN** a REPL script evaluates `hand.uart_mux[1].select("host")`
- **THEN** group 1 reads SEL1 high and SEL2 low

#### Scenario: Group connected internally
- **WHEN** a REPL script evaluates `hand.uart_mux[2].select("external")`
- **THEN** group 2 reads SEL1 low and SEL2 high

#### Scenario: Unknown mux state
- **WHEN** a REPL script evaluates `hand.uart_mux[1].select("internal")`
- **THEN** a `ValueError` is raised and both select pins keep their levels

### Requirement: UART mux select pins are never equal
The two select pins of a UART mux group SHALL always sit at opposite levels,
on the first selection after boot as on every later one. No selection SHALL
leave the group, or pass it through, the isolated state with both pins low or
the forbidden state with both pins high.

#### Scenario: First selection after boot
- **WHEN** after boot the script's first call on group 1 is
  `select("external")`
- **THEN** the group's select pins go from the hardware default to SEL1 low
  and SEL2 high, with no interval in which both are low or both are high

#### Scenario: Switching between the two states
- **WHEN** a group is in one state and a REPL script selects the other
- **THEN** the select pins change to the new state, with no interval in which
  both are low or both are high

### Requirement: UART mux state query
`state()` on a UART mux group SHALL return the position in effect, `host` or
`external`.

#### Scenario: Hardware default is reported
- **WHEN** no script has selected on group 1 since boot and a REPL script
  evaluates `hand.uart_mux[1].state()`
- **THEN** the result is `host`

#### Scenario: State follows the selection
- **WHEN** a REPL script evaluates `select("external")` and then `state()`
- **THEN** the result is `external`

### Requirement: USB mux select
`hand.usb_mux` SHALL expose exactly `select` and `state`. `select(state)` SHALL
accept exactly `host` and `external`. `host` SHALL connect the DUT USB port to
the host PC, with the select pin low. `external` SHALL connect it to the
product-internal counterpart, with the select pin high. Any other argument
SHALL raise `ValueError` and leave the pin unchanged.

#### Scenario: DUT USB connected to the host
- **WHEN** a REPL script evaluates `hand.usb_mux.select("host")`
- **THEN** the select pin reads low and a device on the DUT USB port enumerates
  on the host PC

#### Scenario: DUT USB connected internally
- **WHEN** a REPL script evaluates `hand.usb_mux.select("external")`
- **THEN** the select pin reads high and a device on the DUT USB port no longer
  enumerates on the host PC

#### Scenario: Unknown USB mux state
- **WHEN** a REPL script evaluates `hand.usb_mux.select("isolated")`
- **THEN** a `ValueError` is raised and the select pin keeps its level

#### Scenario: USB mux state query
- **WHEN** no script has selected since boot and a REPL script evaluates
  `hand.usb_mux.state()`, and then again after `select("external")`
- **THEN** the results are `host` and then `external`

### Requirement: Boot leaves switched state at hardware defaults
From boot until a script first uses the corresponding function, the firmware
SHALL leave every power rail disabled, both UART mux groups and the USB mux at
`host`, and the target reset line undriven.

#### Scenario: Rails start disabled
- **WHEN** the board has started and no script has used `hand.power`
- **THEN** every rail's `state()` is `False`

#### Scenario: Muxes start on the host
- **WHEN** the board has started and no script has used a mux
- **THEN** `hand.uart_mux[1].state()`, `hand.uart_mux[2].state()` and
  `hand.usb_mux.state()` are all `host`

#### Scenario: Reset line starts undriven
- **WHEN** the board has started and no script has used `hand.debug`
- **THEN** the board does not drive the target reset line

### Requirement: Soft reset preserves switched state
A MicroPython soft reset SHALL NOT change any power rail, either UART mux
group, the USB mux or the target reset line.

#### Scenario: A rail survives a soft reset
- **WHEN** a script enables the 3.3 V rail and the REPL then performs a soft
  reset
- **THEN** `hand.power.rail("3v3").state()` is `True` afterwards

#### Scenario: A mux position survives a soft reset
- **WHEN** a script selects `external` on the USB mux and the REPL then
  performs a soft reset
- **THEN** `hand.usb_mux.state()` is `external` afterwards

### Requirement: Calls act on the board without the host
Every call in the module SHALL apply its effect on the board directly and
return once the effect is applied. No call SHALL wait for the host or for the
USB links.

#### Scenario: Call with no host attached
- **WHEN** the host has closed the REPL and control ports while a script runs,
  and the script evaluates `hand.power.rail("3v3").on()`
- **THEN** the call returns normally and the 3.3 V output is enabled
