# Spec Delta

## ADDED Requirements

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
