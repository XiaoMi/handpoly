# Spec Delta

## Purpose

Extend the `machine` module beyond register access: digital GPIO via
`machine.Pin` and hardware serial via `machine.UART`, with the same
no-filtering philosophy as phase 1 (no pin-claim or conflict protection).

## RENAMED Requirements

- FROM: `### Requirement: Phase-1 API surface boundary`
- TO: `### Requirement: Phase-2 API surface boundary`

## MODIFIED Requirements

### Requirement: Phase-2 API surface boundary
The phase-2 `machine` module SHALL expose exactly `mem8`, `mem16`, `mem32`,
`Pin`, and `UART` (besides `__name__`). Accessing any other attribute (for
example `ADC`, `PWM`, `I2C`, `SPI`, `Timer`, `reset`) SHALL raise
`AttributeError`. Register and pin access SHALL NOT restrict the address or
pin-id range (out-of-range ids follow pico-sdk behavior), and SHALL NOT
perform any pin-claim or conflict checking: any GPIO the firmware itself
uses (including the SWD pins) may be reconfigured by a script.

#### Scenario: Phase-2 names resolve
- **WHEN** a REPL script evaluates `machine.Pin` and then `machine.UART`
- **THEN** both resolve to type objects without error

#### Scenario: Future peripheral names are absent
- **WHEN** a REPL script evaluates `machine.ADC` or `machine.reset`
- **THEN** an `AttributeError` is raised (these peripheral classes arrive in
  later phases)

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

## ADDED Requirements

### Requirement: Pin construction and configuration
The `machine` module SHALL expose a `Pin` type constructible as
`Pin(id, mode=Pin.IN, pull=Pin.PULL_NONE, value=0)`, accepting integer GPIO
ids with no claim or conflict filtering (0–29 on this build's RP2350A pads;
other ids follow pico-sdk behavior). Modes and pulls use the `Pin` constants
`IN`, `OUT`, `PULL_NONE`, `PULL_UP`, `PULL_DOWN` — upstream rp2 values,
except `PULL_NONE`, which upstream lacks and is defined locally as `0`.

#### Scenario: Constants exist
- **WHEN** a REPL script evaluates `machine.Pin.IN`, `machine.Pin.OUT`,
  `machine.Pin.PULL_NONE`, `machine.Pin.PULL_UP`, and `machine.Pin.PULL_DOWN`
- **THEN** all resolve to integers without error; `IN`, `OUT`, `PULL_UP`,
  `PULL_DOWN` equal the upstream rp2 port's values and `PULL_NONE` equals `0`

#### Scenario: Pull-up input reads high
- **WHEN** a REPL script constructs `p = machine.Pin(10, machine.Pin.IN,
  machine.Pin.PULL_UP)` with nothing externally driving the pin and evaluates
  `p.value()`
- **THEN** the result is `1`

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

### Requirement: UART construction and framing
The `machine` module SHALL expose a `UART` type constructible as
`UART(id, baudrate=115200, timeout=1000)` where `id` selects the RP2350
hardware UART (`0` or `1`; other ids SHALL raise `ValueError`). Framing is
fixed at 8 data bits, no parity, 1 stop bit. Default pads: UART0 transmits
on GPIO0 and receives on GPIO1; UART1 transmits on GPIO4 and receives on
GPIO5. Any other constructor argument SHALL raise `TypeError` this phase.

#### Scenario: Bad UART id
- **WHEN** a REPL script evaluates `machine.UART(2)`
- **THEN** a `ValueError` is raised

#### Scenario: Out-of-scope constructor kwarg
- **WHEN** a REPL script evaluates `machine.UART(0, 115200, bits=7)`
- **THEN** a `TypeError` is raised (word-length options arrive in a later
  phase)

### Requirement: UART data transfer
`uart.write(buf)` SHALL transmit `buf` and return the byte count written.
`uart.read(nbytes=None)` SHALL return up to `nbytes` received bytes (all if
omitted) as `bytes`, or `None` when no data arrives before the read timeout
(`timeout` argument) expires. `uart.readline()` SHALL return bytes through
the next newline, or `None` when the timeout expires with nothing received
(partials returned). `uart.any()` SHALL return `0` when idle, else at least
`1`. `uart.deinit()` SHALL release the UART.

#### Scenario: Write returns the byte count
- **WHEN** a REPL script evaluates `machine.UART(0, 115200).write(b"hand")`
- **THEN** the result is `4` and those bytes appear on the UART0 TX pad

#### Scenario: Non-blocking read with no data
- **WHEN** a REPL script constructs `u = machine.UART(1, 9600, timeout=0)`
  with nothing connected to UART1 and evaluates `u.read()`
- **THEN** the call returns promptly with `None`

#### Scenario: Read returns available bytes
- **WHEN** a REPL script constructs `u = machine.UART(0, 115200)` and, after
  external equipment sends `abcde`, evaluates `u.read(3)`
- **THEN** the result is `b"abc"` (at most `nbytes`, whatever arrived first)

#### Scenario: Any flags availability
- **WHEN** a REPL script evaluates `u.any()` on an idle UART, then again
  after external equipment sends a byte
- **THEN** the first result is `0` and the second is at least `1`

#### Scenario: Deinit then reopen
- **WHEN** a REPL script calls `u.deinit()` and then constructs
  `machine.UART(0, 115200)` again
- **THEN** the new construction succeeds without error
