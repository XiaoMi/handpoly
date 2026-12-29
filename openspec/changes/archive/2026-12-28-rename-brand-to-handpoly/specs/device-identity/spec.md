# Spec Delta

## MODIFIED Requirements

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
