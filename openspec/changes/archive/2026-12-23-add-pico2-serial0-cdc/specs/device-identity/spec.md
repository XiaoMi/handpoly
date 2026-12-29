# Spec Delta

## MODIFIED Requirements

### Requirement: Composite interface naming and numbering
The composite device SHALL name its interfaces via string descriptors and
number its functions contiguously with no gaps: the control CDC `control` on
interfaces 0 and 1, the vendor reset interface `Reset` on interface 2, the
CMSIS-DAP interface `CMSIS-DAP` on interface 3, and the DUT serial CDC `UART`
on interfaces 4 and 5. A board MAY add one board serial CDC named `serial:0` on
the next two interfaces; `pico2` SHALL, on interfaces 6 and 7. The device SHALL
NOT expose a REPL CDC interface.

#### Scenario: Host identifies functions by interface
- **WHEN** a host reads the configuration descriptor and each interface's string descriptor
- **THEN** interface numbers 0/2/3/4 resolve to the control, reset, CMSIS-DAP, and UART names above (the CDC data interfaces carry no string), letting the host bind the right driver per function despite the shared VID/PID

#### Scenario: No REPL interface exists
- **WHEN** a host enumerates every interface of a `hand_rp2354b` device
- **THEN** the composite device carries six interfaces numbered 0 through 5, none of them named `REPL`, and the MicroPython REPL is reachable only through the control link's `repl:0` channel

#### Scenario: A board with a second serial function
- **WHEN** a host enumerates every interface of a `pico2` device
- **THEN** the composite device carries eight interfaces numbered 0 through 7 with no gap, interface 6 resolves to the name `serial:0`, none of them is named `REPL`, and the MicroPython REPL is reachable only through the control link's `repl:0` channel

#### Scenario: DUT serial port binds the standard serial driver
- **WHEN** a host enumerates the device
- **THEN** interfaces 4 and 5 appear as a CDC abstract-control-model serial
  port, so the operating system's own serial driver binds without a vendor
  driver

#### Scenario: Board serial port binds the standard serial driver
- **WHEN** a host enumerates a `pico2` device
- **THEN** interfaces 6 and 7 appear as a CDC abstract-control-model serial
  port, so the operating system's own serial driver binds without a vendor
  driver, on Windows and on Linux and macOS alike
