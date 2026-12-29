# swd-uart-mode Specification

## Purpose

Define which function the DUT debug header's SWCLK and SWDIO lines carry, SWD
or the DUT serial port, who may change it, and what the CMSIS-DAP side may do
in each function, so neither a debug host nor a script can take the other by
surprise.

## Requirements

### Requirement: Two functions with a boot default
The two DUT debug lines SHALL carry exactly one of two functions, `swd` or
`uart`. After any board reset the function SHALL be `swd`.

#### Scenario: Boot default is SWD
- **WHEN** the board has started and a REPL script evaluates
  `hand.debug.state()`
- **THEN** the result is `swd`

### Requirement: Only a script or a reset changes the function
The function SHALL change only when a script calls `hand.debug.select` or when
the board resets. A USB re-enumeration, a MicroPython soft reset, and the host
opening or closing the DUT serial interface SHALL NOT change it.

#### Scenario: Soft reset keeps the function
- **WHEN** a script has selected `uart` and the REPL then performs a soft
  reset
- **THEN** `hand.debug.state()` is `uart`

#### Scenario: Re-enumeration keeps the function
- **WHEN** a script has selected `uart` and the host then re-enumerates the
  USB device
- **THEN** `hand.debug.state()` is `uart` and `DAP_Connect` is still refused

#### Scenario: Closing the serial port keeps the function
- **WHEN** a script has selected `uart` and the host then opens and closes
  the DUT serial interface
- **THEN** `hand.debug.state()` is `uart`

#### Scenario: Reset restores SWD
- **WHEN** the board resets after `uart` was selected
- **THEN** the function is `swd` again

### Requirement: Selection completes or raises
`hand.debug.select(state)` SHALL return only after the function is in effect.
When an SWD connection is open at the moment the request is served, it SHALL
raise `OSError` with errno `EBUSY` and change nothing. When core 0 has not
served the request within 1 second, it SHALL raise `OSError` with errno
`ETIMEDOUT`; the request may still be served afterwards, and `state()` reports
the function in effect.

#### Scenario: Switch to the serial port
- **WHEN** no SWD connection is open and a REPL script evaluates
  `hand.debug.select("uart")`
- **THEN** the call returns and `hand.debug.state()` is `uart`

#### Scenario: Switch back to SWD
- **WHEN** the function is `uart` and a REPL script evaluates
  `hand.debug.select("swd")`
- **THEN** the call returns, `hand.debug.state()` is `swd`, and an SWD host
  can connect afterwards

#### Scenario: SWD connection is open
- **WHEN** a DAP host has sent `DAP_Connect` for SWD without a later
  `DAP_Disconnect` and a REPL script evaluates `hand.debug.select("uart")`
- **THEN** an `OSError` with errno `EBUSY` is raised and
  `hand.debug.state()` is `swd`

#### Scenario: No answer from core 0
- **WHEN** core 0 has not served the request within 1 second
- **THEN** an `OSError` with errno `ETIMEDOUT` is raised, and a later
  `hand.debug.state()` reports the function that ended up in effect

### Requirement: Function query is read-only
`hand.debug.state()` SHALL report the function in effect, `swd` or `uart`,
without changing the lines, the serial port or any SWD connection.

#### Scenario: Query changes nothing
- **WHEN** a REPL script evaluates `hand.debug.state()` while a DAP host
  holds a connection in the `swd` function
- **THEN** the result is `swd` and the host's session continues undisturbed

### Requirement: DAP connection refused while lent
While the function is `uart`, `DAP_Connect` SHALL be answered with port `0`
(disabled) and SHALL NOT touch either line. `DAP_Info` and `DAP_HostStatus`
SHALL still be answered normally.

#### Scenario: Connect is refused
- **WHEN** the function is `uart` and a DAP host sends `DAP_Connect` for SWD
  or for port autodetect
- **THEN** the response carries port `0`, and both lines keep the serial
  function

#### Scenario: Info is still answered
- **WHEN** the function is `uart` and a DAP host sends `DAP_Info` for the
  capabilities
- **THEN** a valid `DAP_Info` response is returned

#### Scenario: Connect works again after switching back
- **WHEN** the function is `swd` and a DAP host sends `DAP_Connect` for SWD
- **THEN** the response carries port `1` as before this change

### Requirement: No DAP path touches the lines while lent
While the function is `uart`, no DAP or session event — worker start, session
epoch change, transfer abort or deadline, `DAP_Disconnect`, a `DAP_Connect`
for a non-SWD port, or `DAP_SWJ_Pins` without a connection — SHALL reconfigure
or drive either line.

#### Scenario: Session epoch changes
- **WHEN** the function is `uart` and a USB reset or control-interface reopen
  starts a new DAP session epoch
- **THEN** both lines keep the serial function and bytes still cross the
  serial interface

#### Scenario: Disconnect while lent
- **WHEN** the function is `uart` and a DAP host sends `DAP_Disconnect`
- **THEN** the response is `DAP_OK` and both lines keep the serial function

#### Scenario: SWJ_Pins without a connection
- **WHEN** the function is `uart` and a DAP host sends `DAP_SWJ_Pins`
- **THEN** both lines keep the serial function

### Requirement: One driver per line
At every instant at most one peripheral, the SWD backend or the serial port,
SHALL drive each of the two lines, including while the function changes.

#### Scenario: Change in either direction
- **WHEN** the function changes from `swd` to `uart` or back
- **THEN** neither line is ever driven by both peripherals, and no level
  other than the idle level of the function being entered appears on it

### Requirement: The function governs only the two debug lines
The `swd`/`uart` function SHALL govern only the two DUT debug lines and the
interfaces behind them. A board serial interface that is not behind those lines
SHALL keep serving bytes in both functions, and no function change, and no DAP or
session event, SHALL reconfigure its peripheral, its pins or its line coding.

#### Scenario: A board serial interface keeps serving
- **WHEN** the function changes from `swd` to `uart` and back while a host holds a board serial interface on other pins
- **THEN** that interface keeps serving bytes and its line coding is unchanged

#### Scenario: An SWD session does not disturb it
- **WHEN** a DAP host opens and closes an SWD session while a board serial interface carries bytes
- **THEN** that interface keeps serving bytes and its pins are not reconfigured

#### Scenario: The debug lines keep the function
- **WHEN** a board serial interface carries bytes
- **THEN** the two debug lines still carry the function in effect, and no driver but the SWD backend or the DUT serial port drives them
