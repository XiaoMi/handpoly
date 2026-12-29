# Spec Delta

## MODIFIED Requirements

### Requirement: Pin construction and configuration
The `machine` module SHALL expose a `Pin` type constructible as
`Pin(id, mode=Pin.IN, pull=Pin.PULL_NONE, value=0)`. It SHALL accept integer
GPIO ids 12–47 on this build's 48-pad RP2354B bank, except 16 and 17, with no
claim or conflict filtering. Ids 0–11, the board's internal power and mux
control nets, and ids 16–17, the DUT debug lines SWCLK and SWDIO, SHALL raise
`ValueError` naming the id, and SHALL NOT write any register. Other ids
keep this port's existing behavior: the id is cut to its low eight bits and
used with no further check, so a negative id or an id of 256 or more can name
one of those nets and is not refused — an accepted limitation, not part of the
guard. Modes and pulls use the `Pin` constants `IN`, `OUT`,
`PULL_NONE`, `PULL_UP`, `PULL_DOWN` — upstream rp2 values, except
`PULL_NONE`, which upstream lacks and is defined locally as `0`.

#### Scenario: Constants exist
- **WHEN** a REPL script evaluates `machine.Pin.IN`, `machine.Pin.OUT`,
  `machine.Pin.PULL_NONE`, `machine.Pin.PULL_UP`, and `machine.Pin.PULL_DOWN`
- **THEN** all resolve to integers without error; `IN`, `OUT`, `PULL_UP`,
  `PULL_DOWN` equal the upstream rp2 port's values and `PULL_NONE` equals `0`

#### Scenario: Pull-up input reads high
- **WHEN** a REPL script constructs `p = machine.Pin(20, machine.Pin.IN,
  machine.Pin.PULL_UP)` with nothing externally driving the pin and evaluates
  `p.value()`
- **THEN** the result is `1`

#### Scenario: Board control pin is refused
- **WHEN** a REPL script evaluates `machine.Pin(1, machine.Pin.OUT)`, GPIO1
  being the 3.3 V rail switch enable
- **THEN** a `ValueError` naming the id is raised and the rail is unchanged

#### Scenario: Refusal precedes any write
- **WHEN** a REPL script evaluates `machine.Pin(0, machine.Pin.OUT, value=1)`,
  GPIO0 being the 1.8 V rail switch enable
- **THEN** a `ValueError` is raised and the 1.8 V rail is not enabled

#### Scenario: Lowest open pin is accepted
- **WHEN** a REPL script evaluates `machine.Pin(12, machine.Pin.IN)`
- **THEN** the pin is constructed without error

#### Scenario: Debug line is refused
- **WHEN** a REPL script evaluates `machine.Pin(16, machine.Pin.OUT)`, GPIO16
  being SWCLK
- **THEN** a `ValueError` naming the id is raised and neither debug line
  changes

#### Scenario: Neighbor of the debug lines is accepted
- **WHEN** a REPL script evaluates `machine.Pin(18, machine.Pin.IN)`
- **THEN** the pin is constructed without error

#### Scenario: Pad above the A-package range is accepted
- **WHEN** a REPL script evaluates `machine.Pin(32, machine.Pin.IN)`
- **THEN** the pin is constructed without error, GPIO32 being one of the pads
  the RP2354B bank adds over the 30-pad package
