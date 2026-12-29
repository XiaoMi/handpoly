# device-identity Specification

## Purpose

Define the stable identity the device presents to hosts and tools — USB
descriptor strings, the CMSIS-DAP `DAP_Info` identity, and the MicroPython
platform/board strings — so discovery, host tooling, and product branding
agree across every identity surface.

## Requirements

### Requirement: USB device descriptor identity
The device SHALL enumerate with USB VID `0x2E8A` and PID `0x0009`, a
manufacturer string of `HANDPoly`, a product string of `HANDPoly`, and a serial
number string equal to the board's unique ID (16 hexadecimal digits). VID/PID
are device-level identity shared by every interface on the composite device.

#### Scenario: Host enumerates the device
- **WHEN** the device is connected to a host and reads the device descriptor and string descriptors
- **THEN** the descriptor reports idVendor `0x2E8A` and idProduct `0x0009`, and the manufacturer and product string indices resolve to `HANDPoly` and `HANDPoly`

#### Scenario: Serial number is board-unique
- **WHEN** two boards with different unique IDs are connected and their USB serial strings are read
- **THEN** each reports its own 16-hex-digit board unique ID and the two strings differ

### Requirement: CMSIS-DAP protocol identity
The CMSIS-DAP implementation SHALL answer `DAP_Info` vendor ID (0x01) with
`HANDPoly`, product ID (0x02) with `HANDPoly`, and serial number (0x03) with the
same board unique ID reported as the USB serial string.

#### Scenario: Host tool queries DAP identity
- **WHEN** a CMSIS-DAP host tool sends `DAP_Info` for IDs 0x01, 0x02 and 0x03
- **THEN** the responses are `HANDPoly`, `HANDPoly`, and the USB serial string, so tools display the same identity the USB descriptors show

### Requirement: MicroPython platform identity
The MicroPython environment SHALL report `sys.platform` as `hand`, and the
REPL banner and `sys.implementation._machine` SHALL include the machine name
`HANDPoly with RP2350`.

#### Scenario: REPL identifies the board
- **WHEN** a host opens the REPL and evaluates `sys.platform` and `sys.implementation._machine`
- **THEN** the results are `hand` and a machine string containing `HANDPoly with RP2350`

#### Scenario: REPL banner names the board
- **WHEN** a terminal connects to the REPL and reads the startup banner
- **THEN** the banner includes `HANDPoly with RP2350`

### Requirement: Identity consistency across surfaces
Every identity surface that reports a vendor name, product name, or serial
string SHALL report `HANDPoly`, `HANDPoly`, and the board's unique ID string
respectively; no surface SHALL report a product or vendor name that the others
do not.

#### Scenario: USB and CMSIS-DAP identity agree
- **WHEN** a host reads the USB product string and the `DAP_Info` product ID on the same board
- **THEN** both are `HANDPoly` (and likewise `HANDPoly` for vendor, and identical serials)

#### Scenario: Host-side identity assertions
- **WHEN** the host-side test suite runs against a connected board
- **THEN** it asserts the USB string descriptors, the `DAP_Info` identity, and the MicroPython platform strings against the values in this spec, failing on any drift between surfaces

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
