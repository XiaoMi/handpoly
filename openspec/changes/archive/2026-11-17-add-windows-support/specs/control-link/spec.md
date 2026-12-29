# Spec Delta

## ADDED Requirements

### Requirement: Board port line settings

A host SHALL open a board port - the control-link port and the MicroPython REPL port alike - at 115200
baud, eight data bits, no parity, one stop bit and no flow control, and SHALL keep those settings for as
long as the port is open. A capture port is not a board port: it is a bridge's UART, opened at the
settings its channel's configuration names.

#### Scenario: Unix behaviour is unchanged

- **WHEN** a host opens either port on Unix
- **THEN** it applies exactly these settings, which is what it already did

#### Scenario: An unopenable port keeps its message

- **WHEN** the port cannot be opened
- **THEN** the refusal names the path and the reason, and this requirement adds nothing to it

### Requirement: DTR stays asserted while a board port is open

A host SHALL request DTR as part of opening a board port and SHALL NOT clear it while the port stays
open. A board's USB stack treats an unasserted DTR as a disconnected channel and stops serving it; the
Unix terminal layer raises DTR on open, while Windows leaves it low unless the host asks.

#### Scenario: A refused request is not an open failure

- **WHEN** a serial driver refuses the DTR request while the port opens successfully
- **THEN** the port stays open and the board's silence is reported against the exchange budget, not as an open failure

#### Scenario: The control port answers on Windows

- **WHEN** a host opens a board's control-link port on Windows and sends a request the board implements
- **THEN** the board answers within the exchange budget, because DTR was asserted with the open

#### Scenario: The REPL port answers on Windows

- **WHEN** a host opens a board's REPL port on Windows
- **THEN** the board's banner and prompt arrive, with no console-mode change and no byte written that the operator did not ask for
