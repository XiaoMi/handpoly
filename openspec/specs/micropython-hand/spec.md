# micropython-hand Specification

## Purpose

Define the `hand` module exposed to plugin scripts on the MicroPython REPL:
named control of the board's power rails, UART mux groups
and USB mux, so product plugins never handle board pin numbers.

## Requirements

### Requirement: hand module availability
The MicroPython environment SHALL provide an importable module named `hand`
whose `__name__` is `hand`. Besides `__name__`, the module's own API SHALL
expose exactly `board`, `power`, `mux` and `debug`; accessing any unprovided
API name SHALL raise `AttributeError`.

Exposed-name lists in this capability SHALL cover only module- or
resource-provided API names; interpreter attributes SHALL retain normal
behavior and SHALL NOT count as API names.

#### Scenario: Module imports in the REPL
- **WHEN** a REPL session evaluates `import hand` and then `hand.__name__`
- **THEN** the import succeeds and evaluates to `hand`

#### Scenario: Board functions resolve
- **WHEN** a REPL script evaluates `hand.board`, `hand.power`, `hand.mux` and
  `hand.debug`
- **THEN** all four resolve without error

#### Scenario: Unprovided names are absent
- **WHEN** a REPL script evaluates `hand.uart_mux`, `hand.usb_mux`, `hand.adc`
  or `hand.led`
- **THEN** an `AttributeError` is raised

#### Scenario: Interpreter attributes retain normal behavior
- **WHEN** a REPL script evaluates `hand.__dict__` and `hand.__class__`
- **THEN** both retain their normal interpreter behavior and do not add
  board-control API names to the module

### Requirement: Rail name inventory
`hand.power.names()` SHALL return a tuple of the target board's declared rail
names in descriptor order (for example,
`('1v8', '3v3', '5v', '12v', 'dc1', 'dc2', 'dc3')` on `hand_rp2354b`).

#### Scenario: Rail names are listed in board order
- **WHEN** a REPL script on `hand_rp2354b` evaluates `hand.power.names()`
- **THEN** the result is `('1v8', '3v3', '5v', '12v', 'dc1', 'dc2', 'dc3')`

### Requirement: Power rail switching by name
`hand.power` SHALL expose exactly `rail`, `names` and `all_off`.
`hand.power.rail(name)` SHALL accept exactly the target board's declared rail
names and return a switch object exposing exactly `on`, `off` and `state`.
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
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `hand.power.rail("5v").on()`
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
`hand.power.all_off()` SHALL disable the switches of all rails declared by the
target board before returning.

#### Scenario: Everything is switched off
- **WHEN** several rails are enabled and a REPL script evaluates
  `hand.power.all_off()`
- **THEN** every rail's `state()` is `False`

### Requirement: UART mux select pins are never equal
On boards with complementary dual-pin UART mux groups (such as `uart1` and
`uart2` on `hand_rp2354b`), the two select pins of a group SHALL always sit at
opposite levels, on the first selection after boot as on every later one. No
selection SHALL leave the group, or pass it through, the isolated state with
both pins low or the forbidden state with both pins high.

#### Scenario: First selection after boot
- **WHEN** after boot the script's first call on `hand_rp2354b` is
  `hand.mux("uart1").select("external")`
- **THEN** the group's select pins go from the hardware default to SEL1 low
  and SEL2 high, with no interval in which both are low or both are high

#### Scenario: Switching between the two states
- **WHEN** `hand.mux("uart1")` is in one state and a REPL script selects the
  other
- **THEN** the select pins change to the new state, with no interval in which
  both are low or both are high

### Requirement: Boot leaves switched state at hardware defaults
From boot until a script first uses the corresponding function, the firmware
SHALL leave every power rail disabled, every mux at its declared hardware
default (`host` for `uart1`, `uart2`, and `usb` on `hand_rp2354b`), and the
target reset line undriven.

#### Scenario: Rails start disabled
- **WHEN** the board has started and no script has used `hand.power`
- **THEN** every rail's `state()` is `False`

#### Scenario: Muxes start on the host
- **WHEN** `hand_rp2354b` has started and no script has used a mux
- **THEN** `hand.mux("uart1").state()`, `hand.mux("uart2").state()` and
  `hand.mux("usb").state()` are all `"host"`

#### Scenario: Reset line starts undriven
- **WHEN** the board has started and no script has used `hand.debug`
- **THEN** the board does not drive the target reset line

### Requirement: Soft reset preserves switched state
A MicroPython soft reset SHALL NOT change any power rail, any mux position, or
the target reset line.

#### Scenario: A rail survives a soft reset
- **WHEN** a script enables the 3.3 V rail and the REPL then performs a soft
  reset
- **THEN** `hand.power.rail("3v3").state()` is `True` afterwards

#### Scenario: A mux position survives a soft reset
- **WHEN** a script selects `"external"` on `hand.mux("usb")` and the REPL then
  performs a soft reset
- **THEN** `hand.mux("usb").state()` is `"external"` afterwards

### Requirement: Calls act on the board without the host
Every call in the module SHALL apply its effect on the board directly and
return once the effect is applied. No call SHALL wait for the host or for the
USB links.

#### Scenario: Call with no host attached
- **WHEN** the host has closed the REPL and control ports while a script runs,
  and the script evaluates `hand.power.rail("3v3").on()`
- **THEN** the call returns normally and the 3.3 V output is enabled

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

### Requirement: Board identifier

`hand.board` SHALL evaluate to the compiled target board identifier string (for
example, `hand_rp2354b`).

#### Scenario: Board identifier reports the compiled target

- **WHEN** a REPL session on `hand_rp2354b` evaluates `hand.board`
- **THEN** the result is `"hand_rp2354b"`

### Requirement: Mux addressing and introspection by name

`hand.mux` SHALL expose `names()` and be callable as `hand.mux(name)`.
`hand.mux.names()` SHALL return a tuple of the target board's declared mux
names in descriptor order (`('uart1', 'uart2', 'usb')` on `hand_rp2354b`).
`hand.mux(name)` SHALL return a handle exposing `select`, `state`, and
`states`. Any unknown or non-string name SHALL raise `ValueError` and change no
hardware.

#### Scenario: Mux names are listed in board order

- **WHEN** a REPL script on `hand_rp2354b` evaluates `hand.mux.names()`
- **THEN** the result is `('uart1', 'uart2', 'usb')`

#### Scenario: Named muxes resolve

- **WHEN** a REPL script on `hand_rp2354b` evaluates `hand.mux("uart1")`,
  `hand.mux("uart2")`, and `hand.mux("usb")`
- **THEN** all three resolve to mux handles without error

#### Scenario: Unknown or non-string mux name raises ValueError

- **WHEN** a REPL script evaluates `hand.mux("i2c")` or `hand.mux(1)` on
  `hand_rp2354b`
- **THEN** a `ValueError` is raised and no hardware pin changes

#### Scenario: Wrong arity on hand.mux raises TypeError

- **WHEN** a REPL script evaluates `hand.mux()` or `hand.mux("usb", "extra")`
- **THEN** a `TypeError` is raised and no hardware pin changes

### Requirement: Mux state selection and query

On a mux handle, `states()` SHALL return a tuple of that mux's legal state
names in descriptor order, `state()` SHALL return the state name currently in
effect, and `select(state)` SHALL apply the requested legal state before
returning. Any unknown or non-string state argument SHALL raise `ValueError`
and leave all pins unchanged. Boards using canonical names (`host`, `external`,
`off`, `isolated`) SHALL preserve consistent semantics across targets.

#### Scenario: Legal states are inspectable

- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `hand.mux("uart1").states()` and `hand.mux("usb").states()`
- **THEN** both return `('host', 'external')`

#### Scenario: UART mux selects host and external

- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `hand.mux("uart1").select("host")` and `hand.mux("uart2").select("external")`
- **THEN** group 1 drives SEL1 high and SEL2 low, group 2 drives SEL1 low and
  SEL2 high, and their `state()` calls return `"host"` and `"external"`

#### Scenario: USB mux selects host and external

- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `hand.mux("usb").select("external")` and then `hand.mux("usb").select("host")`
- **THEN** the select pin drives high then low, a DUT on the USB port
  disconnects from then enumerates on the host PC, and `state()` follows

#### Scenario: Unknown or non-string state raises ValueError

- **WHEN** a REPL script evaluates `hand.mux("uart1").select("internal")` or
  `hand.mux("usb").select(0)`
- **THEN** a `ValueError` is raised and all mux pins keep their prior levels

### Requirement: Boards may declare no rails or muxes

The `hand` API SHALL support target boards whose descriptor declares no rails,
no muxes, or both: `hand.power.names()` and `hand.mux.names()` SHALL return
empty tuples, every rail name passed to `hand.power.rail` and every mux name
passed to `hand.mux` SHALL raise `ValueError` and change no hardware,
`hand.power.all_off()` SHALL disable nothing and return normally, and the
module's own API surface (`board`, `power`, `mux`, `debug`) SHALL be otherwise
unchanged.

#### Scenario: An empty power namespace

- **WHEN** a target board's descriptor declares no rails and a REPL script
  evaluates `hand.power.names()` and then `hand.power.rail("3v3")`
- **THEN** `names()` returns `()` and the rail lookup raises `ValueError` with
  no hardware pin changes

#### Scenario: An empty mux namespace

- **WHEN** a target board's descriptor declares no muxes and a REPL script
  evaluates `hand.mux.names()` and then `hand.mux("uart1")`
- **THEN** `names()` returns `()` and the mux lookup raises `ValueError` with
  no hardware pin changes

#### Scenario: All off on a board with no rails

- **WHEN** a target board's descriptor declares no rails and a REPL script
  evaluates `hand.power.all_off()`
- **THEN** the call returns normally, having changed nothing

#### Scenario: The rest of the module is unchanged

- **WHEN** a REPL script on such a board evaluates `hand.board`,
  `hand.power`, `hand.mux` and `hand.debug`, then calls
  `hand.debug.select("uart")` and back
- **THEN** all four resolve, `hand.board` names the target board, and the
  debug function select behaves exactly as on any other board
