# Spec Delta

## RENAMED Requirements

- FROM: `### Requirement: Phase-2 API surface boundary`
- TO: `### Requirement: API surface boundary`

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
beyond the board control pins GPIO0–11, which `Pin` refuses, and SHALL NOT
perform any pin-claim or conflict checking: any other GPIO the firmware itself
uses (including the SWD pins) may be reconfigured by a script.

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
- **WHEN** a REPL script constructs `machine.Pin(16, machine.Pin.OUT)` — a pin
  the firmware drives for SWD — and writes to it
- **THEN** the write is performed without any claim or conflict check; wedging
  an active debug session is accepted behavior, recoverable via watchdog
  reboot or double-reset BOOTSEL

### Requirement: Pin construction and configuration
The `machine` module SHALL expose a `Pin` type constructible as
`Pin(id, mode=Pin.IN, pull=Pin.PULL_NONE, value=0)`. It SHALL accept integer
GPIO ids 12–29 on this build's RP2350A pads with no claim or conflict
filtering. Ids 0–11, the board's internal power and mux control nets, SHALL
raise `ValueError` naming the id, and SHALL NOT write any register. Other ids
follow pico-sdk behavior. Modes and pulls use the `Pin` constants `IN`, `OUT`,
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

## REMOVED Requirements

### Requirement: UART construction and framing
**Reason**: `machine.UART` binds UART0 and UART1 to fixed pads that are the
board's internal control nets (GPIO0 is the SW1V8 rail enable, GPIO4 the SWDC1
pass-through enable), so constructing a UART drives a power switch with its
idle TX level. Scripts do not use a UART; the DUT serial path reaches the host
over CDC in a later change.
**Migration**: None is required. No plugin uses `machine.UART`. A script-driven
UART with explicit pins can be introduced later if a plugin needs one.

### Requirement: UART data transfer
**Reason**: Removed together with the `UART` type; see UART construction and
framing above.
**Migration**: None is required. No plugin uses `machine.UART`.
