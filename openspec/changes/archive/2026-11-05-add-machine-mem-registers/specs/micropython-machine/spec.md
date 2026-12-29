# Spec Delta

## Purpose

Define the `machine` module exposed by the MicroPython environment on the REPL:
the hardware-facing API surface for Python scripts. Phase 1 covers
memory-mapped register access (`mem8`/`mem16`/`mem32`); the capability grows to
dedicated peripheral classes in later phases.

## ADDED Requirements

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

### Requirement: Phase-1 API surface boundary
The phase-1 `machine` module SHALL expose only `mem8`, `mem16`, and `mem32`
(besides `__name__`). Accessing any other attribute (for example `Pin`, `ADC`,
`UART`, `reset`) SHALL raise `AttributeError`. Register access SHALL NOT
restrict the address range: any address Python can name may be accessed, with
misalignment as the only built-in check.

#### Scenario: Future peripheral names are absent
- **WHEN** a REPL script evaluates `machine.Pin`
- **THEN** an `AttributeError` is raised (the peripheral classes arrive in a
  later phase)

#### Scenario: Register access is unfiltered
- **WHEN** a REPL script reads a system address such as the RP2350 watchdog
  scratch register via `machine.mem32`
- **THEN** the read is performed and its value returned; the module adds no
  address-range filtering beyond alignment
