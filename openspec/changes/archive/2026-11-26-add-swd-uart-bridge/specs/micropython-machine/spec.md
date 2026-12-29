# Spec Delta

## MODIFIED Requirements

### Requirement: API surface boundary
The `machine` module's own API SHALL expose exactly `mem8`, `mem16`, `mem32`
and `Pin` (besides `__name__`). Accessing any unprovided API name (for example
`UART`, `ADC`, `PWM`, `I2C`, `SPI`, `Timer`, `reset`) SHALL raise
`AttributeError`. Interpreter-provided attributes, such as `__dict__` and
`__class__`, SHALL retain their normal interpreter behavior and SHALL NOT
count as additional API names.

Register access SHALL NOT restrict the address range (out-of-range addresses
follow pico-sdk behavior). Pin access SHALL NOT restrict the pin-id range
beyond two groups that `Pin` refuses — the board control pins GPIO0–11 and
the DUT debug lines GPIO16–17 — and SHALL NOT perform any pin-claim or
conflict checking: any other GPIO, the target reset line included, may be
reconfigured by a script.

#### Scenario: Phase-2 names resolve
- **WHEN** a REPL script evaluates `machine.mem8`, `machine.mem16`,
  `machine.mem32` and `machine.Pin`
- **THEN** all resolve without error

#### Scenario: UART is absent
- **WHEN** a REPL script evaluates `machine.UART`
- **THEN** an `AttributeError` is raised

#### Scenario: Future peripheral names are absent
- **WHEN** a REPL script evaluates `machine.ADC` or `machine.reset`
- **THEN** an `AttributeError` is raised (these peripheral classes arrive in
  later phases)

#### Scenario: Interpreter attributes retain normal behavior
- **WHEN** a REPL script evaluates `machine.__dict__` and `machine.__class__`
- **THEN** both retain their normal interpreter behavior and do not add
  peripheral API names to the module

#### Scenario: Register access is unfiltered
- **WHEN** a REPL script reads a system address such as the RP2350 watchdog
  scratch register via `machine.mem32`
- **THEN** the read is performed and its value returned; the module adds no
  address-range filtering beyond alignment

#### Scenario: Pin access is unguarded
- **WHEN** a REPL script constructs `machine.Pin(19, machine.Pin.OUT)` — the
  target reset line, which `hand.debug` also drives — and writes to it
- **THEN** the write is performed without any claim or conflict check

### Requirement: Pin construction and configuration
The `machine` module SHALL expose a `Pin` type constructible as
`Pin(id, mode=Pin.IN, pull=Pin.PULL_NONE, value=0)`. It SHALL accept integer
GPIO ids 12–29 on this build's RP2350A pads, except 16 and 17, with no claim
or conflict filtering. Ids 0–11, the board's internal power and mux control
nets, and ids 16–17, the DUT debug lines SWCLK and SWDIO, SHALL raise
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
