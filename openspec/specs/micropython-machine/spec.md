# micropython-machine Specification

## Purpose

Define the `machine` module exposed by the MicroPython environment on the REPL:
the hardware-facing API surface for Python scripts. Phase 1 covers
memory-mapped register access (`mem8`/`mem16`/`mem32`); the capability grows to
dedicated peripheral classes in later phases.

## Requirements

### Requirement: machine module availability
The MicroPython environment SHALL provide an importable module named `machine`
whose `__name__` is `machine`, so REPL scripts can reach hardware APIs through
`import machine`.

#### Scenario: Module imports in the REPL
- **WHEN** a REPL session evaluates `import machine` and then `machine.__name__`
- **THEN** the import succeeds and evaluates to `machine`

### Requirement: Register access width selection
The `machine` module SHALL expose exactly three register-access objects:
`mem8`, `mem16`, and `mem32`. Subscripting one with an integer address reads
the 8/16/32-bit unsigned value stored at that address; assigning an integer to
the subscript writes that value (truncated to the object's width) to the
address.

#### Scenario: 32-bit register read
- **WHEN** a REPL script evaluates `machine.mem32[ADDR]` for a readable
  32-bit-mapped register address
- **THEN** the result is the unsigned 32-bit value at that address

#### Scenario: 8-bit register write then read
- **WHEN** a REPL script assigns `machine.mem8[ADDR] = VALUE` and then reads
  `machine.mem8[ADDR]` back for a writable register address
- **THEN** the read returns the low 8 bits of `VALUE`

#### Scenario: 16-bit access
- **WHEN** a REPL script reads `machine.mem16[ADDR]`
- **THEN** the result is the unsigned 16-bit value at `ADDR`

### Requirement: Address alignment
Accesses through `mem8`, `mem16`, and `mem32` SHALL require the address to be
aligned to the access width (1/2/4 bytes). A misaligned address SHALL raise
`ValueError` reporting the address and required alignment, and SHALL NOT
perform any memory access.

#### Scenario: Misaligned 32-bit access raises
- **WHEN** a REPL script evaluates `machine.mem32[ADDR]` where `ADDR` is not a
  multiple of 4
- **THEN** a `ValueError` is raised naming the address and the alignment, and
  no access is performed

### Requirement: API surface boundary
The `machine` module's own API SHALL expose exactly `mem8`, `mem16`, `mem32`
and `Pin` (besides `__name__`). Accessing any unprovided API name (for example
`UART`, `ADC`, `PWM`, `I2C`, `SPI`, `Timer`, `reset`) SHALL raise
`AttributeError`. Interpreter-provided attributes, such as `__dict__` and
`__class__`, SHALL retain their normal interpreter behavior and SHALL NOT
count as additional API names.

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

### Requirement: Register access range
Register access SHALL NOT restrict the address range; out-of-range addresses
follow pico-sdk behavior.

#### Scenario: Register access is unfiltered
- **WHEN** a REPL script reads a system address such as the RP2350 watchdog
  scratch register via `machine.mem32`
- **THEN** the read is performed and its value returned; the module adds no
  address-range filtering beyond alignment

### Requirement: Pin level read and drive
`pin.value()` SHALL return the pin's logic level (the driven level on an OUT
pin, the sampled pad level on an IN pin). On an OUT pin, `pin.value(v)`,
`pin.on()`, and `pin.off()` SHALL drive high/low; `pin.toggle()` SHALL invert
the level. `pin.init(mode=None, pull=None, value=None)` SHALL reconfigure an
existing pin, changing only the given arguments.

#### Scenario: Output write drives the level
- **WHEN** a REPL script constructs `p = machine.Pin(25, machine.Pin.OUT)`,
  calls `p.value(1)`, and evaluates `p.value()`
- **THEN** the result is `1`

#### Scenario: Toggle inverts the level
- **WHEN** a REPL script calls `p.value(1)` then `p.toggle()` on an OUT pin
  and evaluates `p.value()`
- **THEN** the result is `0`

### Requirement: Pin construction and pull configuration
The `machine` module SHALL expose a `Pin` type constructible as
`Pin(id, mode=Pin.IN, pull=Pin.PULL_NONE, value=0)`, with `IN`, `OUT`,
`PULL_UP` and `PULL_DOWN` equal to the upstream rp2 port's values and
`PULL_NONE` defined locally as `0`.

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

### Requirement: GPIO id whitelist derived from the board descriptor
`machine.Pin` SHALL accept exactly the target board's unreserved integer GPIO
ids in `0..gpio_count-1` (`12–15` and `20–47` on `hand_rp2354b`), derived from
the board's declared pad count minus all pins claimed by board rails, muxes,
and reserved nets.

#### Scenario: Lowest open pin is accepted
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(12, machine.Pin.IN)`
- **THEN** the pin is constructed without error

#### Scenario: Pad above the A-package range is accepted
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(32, machine.Pin.IN)`
- **THEN** the pin is constructed without error, GPIO32 being one of the pads
  the RP2354B bank adds over the 30-pad package

#### Scenario: A pin a board's static channel drives is refused
- **WHEN** a REPL script on `pico2` evaluates `machine.Pin(4, machine.Pin.OUT)`,
  GPIO4 being the transmit pin of the board's static `serial:0` channel
- **THEN** a `ValueError` naming the id is raised, the message reports the id as
  reserved by the board, and the channel's line is not reconfigured

### Requirement: Reserved and nonexistent ids are refused before any write
Any other id SHALL raise `ValueError` naming the id exactly as written, before
any truncation (including low-byte aliases such as `256`), and SHALL NOT write
any register. The message SHALL distinguish ids reserved by board rails,
muxes, and reserved nets from ids naming no GPIO pad on this board.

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

#### Scenario: Debug line is refused
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(16, machine.Pin.OUT)`, GPIO16 being SWCLK
- **THEN** a `ValueError` naming the id is raised, the message reports the id
  as reserved by the board, and neither debug line changes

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

### Requirement: Pin access is unguarded
Beyond the id check, `machine.Pin` SHALL perform no claim or conflict
filtering; reads and writes on a successfully constructed pin SHALL be
performed as requested.

#### Scenario: Pin access is unguarded
- **WHEN** a REPL script on `hand_rp2354b` constructs
  `machine.Pin(20, machine.Pin.OUT)` — the pad directly above the reset line —
  and writes to it
- **THEN** the write is performed without any claim or conflict check
