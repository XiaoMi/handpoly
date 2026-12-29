# Spec Delta

## ADDED Requirements

### Requirement: Composite interface naming and numbering
The composite device SHALL name its interfaces via string descriptors and
number its functions contiguously with no gaps: the control CDC `control` on
interfaces 0 and 1, the vendor reset interface `Reset` on interface 2, the
CMSIS-DAP interface `CMSIS-DAP` on interface 3, and the DUT serial CDC `UART`
on interfaces 4 and 5. The device SHALL NOT expose a REPL CDC interface.

#### Scenario: Host identifies functions by interface
- **WHEN** a host reads the configuration descriptor and each interface's string descriptor
- **THEN** interface numbers 0/2/3/4 resolve to the control, reset, CMSIS-DAP, and UART names above (the CDC data interfaces carry no string), letting the host bind the right driver per function despite the shared VID/PID

#### Scenario: No REPL interface exists
- **WHEN** a host enumerates every interface of the device
- **THEN** the composite device carries six interfaces numbered 0 through 5, none of them named `REPL`, and the MicroPython REPL is reachable only through the control link's `repl:0` channel

#### Scenario: DUT serial port binds the standard serial driver
- **WHEN** a host enumerates the device
- **THEN** interfaces 4 and 5 appear as a CDC abstract-control-model serial
  port, so the operating system's own serial driver binds without a vendor
  driver

## REMOVED Requirements

### Requirement: Composite interface naming
**Reason**: The REPL CDC interface is removed and the remaining functions renumber contiguously, so the old rule - which pinned the REPL to interface 0 and promised the earlier functions' numbers never move - no longer describes any build.

**Migration**: The ADDED requirement `Composite interface naming and numbering` in this delta states the new contiguous numbering; no consumer keeps the old interface numbers, and host interface constants follow the same renumbering.
