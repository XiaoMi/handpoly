# Spec Delta

## ADDED Requirements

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
