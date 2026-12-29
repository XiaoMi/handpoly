# Spec Delta

## MODIFIED Requirements

### Requirement: Pin construction and id whitelist
The `machine` module SHALL expose a `Pin` type constructible as
`Pin(id, mode=Pin.IN, pull=Pin.PULL_NONE, value=0)` and SHALL accept exactly
the target board's unreserved integer GPIO ids in `0..gpio_count-1` (12–15 and
20–47 on `hand_rp2354b`), derived from the board's declared pad count minus
all pins claimed by board rails, muxes, and reserved nets, with no claim or
conflict filtering beyond the id check, tested exactly as written, before any
truncation and before any register write. Any other id SHALL raise `ValueError`
naming the id and SHALL NOT write any register; the message distinguishes
reserved board nets from ids naming no pad on this board.

#### Scenario: Constants exist
- **WHEN** a REPL script evaluates `machine.Pin.IN`, `machine.Pin.OUT`,
  `machine.Pin.PULL_NONE`, `machine.Pin.PULL_UP`, and `machine.Pin.PULL_DOWN`
- **THEN** all resolve to integers without error; `IN`, `OUT`, `PULL_UP`,
  `PULL_DOWN` equal the upstream rp2 port's values and `PULL_NONE` equals `0`
  (upstream lacks `PULL_NONE`; this port defines it locally as `0`)

#### Scenario: Pull-up input reads high
- **WHEN** a REPL script on `hand_rp2354b` constructs
  `p = machine.Pin(20, machine.Pin.IN, machine.Pin.PULL_UP)` with nothing
  externally driving the pin and evaluates `p.value()`
- **THEN** the result is `1`

#### Scenario: Board control pin is refused
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(1, machine.Pin.OUT)`, GPIO1 being the 3.3 V rail switch enable
- **THEN** a `ValueError` naming the id is raised, the message reports the id
  as reserved by the board, and the rail is unchanged

#### Scenario: Refusal precedes any write
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(0, machine.Pin.OUT, value=1)`, GPIO0 being the 1.8 V rail
  switch enable
- **THEN** a `ValueError` is raised and the 1.8 V rail is not enabled

#### Scenario: Lowest open pin is accepted
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(12, machine.Pin.IN)`
- **THEN** the pin is constructed without error

#### Scenario: Debug line is refused
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(16, machine.Pin.OUT)`, GPIO16 being SWCLK
- **THEN** a `ValueError` naming the id is raised, the message reports the id
  as reserved by the board, and neither debug line changes

#### Scenario: Pad above the A-package range is accepted
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(32, machine.Pin.IN)`
- **THEN** the pin is constructed without error, GPIO32 being one of the pads
  the RP2354B bank adds over the 30-pad package

#### Scenario: SWO line is refused
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(18, machine.Pin.OUT)`, GPIO18 being the SWO trace line
- **THEN** a `ValueError` naming the id is raised, the message reports the id
  as reserved by the board, and the line is not reconfigured

#### Scenario: Reset line is refused
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(19, machine.Pin.OUT, value=1)`, GPIO19 being nRESET_OUT
- **THEN** a `ValueError` naming the id is raised, the message reports the id
  as reserved by the board, and the reset line is not driven

#### Scenario: Pad above the bank is refused
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(48, machine.Pin.IN)`
- **THEN** a `ValueError` naming the id is raised, the message reports that
  the id names no GPIO on this board, and no register is written

#### Scenario: Negative id is refused
- **WHEN** a REPL script evaluates `machine.Pin(-1, machine.Pin.IN)`
- **THEN** a `ValueError` naming the id is raised, the message reports that
  the id names no GPIO on this board, and no register is written

#### Scenario: Low-byte alias is refused
- **WHEN** a REPL script evaluates `machine.Pin(256, machine.Pin.OUT,
  value=1)`, the id whose low eight bits are GPIO0's number — the 1.8 V rail
  switch enable that the old truncating behavior reached
- **THEN** a `ValueError` naming the id as written (256) is raised, the
  message reports that the id names no GPIO on this board, and the 1.8 V rail
  is not enabled

#### Scenario: Pin access is unguarded
- **WHEN** a REPL script on `hand_rp2354b` constructs
  `machine.Pin(20, machine.Pin.OUT)` — the pad directly above the reset line —
  and writes to it
- **THEN** the write is performed without any claim or conflict check
