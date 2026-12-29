# Spec Delta

## MODIFIED Requirements

### Requirement: Composite interface naming
The composite device SHALL name its interfaces via string descriptors: the
REPL CDC `REPL`, the control CDC `control`, the vendor reset interface
`Reset`, the CMSIS-DAP interface `CMSIS-DAP`, and the DUT serial CDC `UART`.
The DUT serial CDC SHALL be appended after CMSIS-DAP as interface 6
(communication, carrying the string) and interface 7 (data). The interface
numbers of the four earlier functions SHALL NOT move.

#### Scenario: Host identifies functions by interface
- **WHEN** a host reads the configuration descriptor and each interface's string descriptor
- **THEN** interface numbers 0/2/4/5/6 resolve to the REPL, control, reset, CMSIS-DAP, and UART names above (the CDC data interfaces carry no string), letting the host bind the right driver per function despite the shared VID/PID

#### Scenario: Existing lookups keep working
- **WHEN** a host tool that binds the REPL and the control link by interface
  numbers 0 and 2 enumerates the device
- **THEN** it binds them exactly as before this change

#### Scenario: DUT serial port binds the standard serial driver
- **WHEN** a host enumerates the device
- **THEN** interfaces 6 and 7 appear as a CDC abstract-control-model serial
  port, so the operating system's own serial driver binds without a vendor
  driver
