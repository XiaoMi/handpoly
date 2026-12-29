# dut-uart-bridge Specification

## Purpose

Define the DUT serial port behind the debug header's two lent lines: how
bytes cross the third CDC interface in each function, which line coding the
host sets, and what the bridge does and does not promise about delivery.

## Requirements

### Requirement: Byte path while lent
While the function is `uart`, bytes received on the target board's configured
DUT receive line (GPIO17 on `hand_rp2354b`) SHALL be delivered to the host on
the DUT serial interface in the order received, and bytes the host sends on
that interface SHALL be transmitted on the target board's configured DUT
transmit line (GPIO16 on `hand_rp2354b`) in the order sent. The bridge SHALL
NOT alter the bytes. The receive line SHALL be pulled up, so an unconnected
input reads idle.

#### Scenario: DUT to host
- **WHEN** an external sender delivers `abc` at the configured line coding to
  the receive line
- **THEN** the host reads `abc` from the DUT serial interface

#### Scenario: Host to DUT
- **WHEN** the host writes `hand` to the DUT serial interface
- **THEN** those bytes appear on the transmit line

#### Scenario: Loopback
- **WHEN** the transmit line is wired to the receive line and the host writes
  `loop` to the DUT serial interface
- **THEN** the host reads `loop` back

#### Scenario: Nothing connected
- **WHEN** the function is `uart` and nothing is wired to the receive line
- **THEN** the host reads no bytes from the DUT serial interface

### Requirement: Line coding comes from the host
The DUT serial interface SHALL take its bit rate, data bits, parity and stop
bits from the line coding the host sends when it configures the port. It SHALL
apply 5 to 8 data bits, 1 or 2 stop bits, and no, odd or even parity. Until
the host sends a line coding, the port SHALL run at 115200 bit/s with 8 data
bits, no parity and 1 stop bit. A value the UART cannot produce — bit rate 0,
1.5 stop bits, mark or space parity — SHALL leave the previous line coding in
effect.

#### Scenario: Host sets a non-default coding
- **WHEN** the host configures the port as 9600 bit/s, 7 data bits, even
  parity, 1 stop bit and an external sender transmits that way
- **THEN** the host reads the bytes correctly

#### Scenario: Default before any configuration
- **WHEN** the host has sent no line coding since enumeration and an external
  sender transmits at 115200 bit/s, 8 data bits, no parity, 1 stop bit
- **THEN** the host reads the bytes correctly

#### Scenario: Unsupported value keeps the previous coding
- **WHEN** the host sends a line coding with 1.5 stop bits
- **THEN** the port keeps its previous stop bits

#### Scenario: Zero bit rate keeps the previous coding
- **WHEN** the host sends a line coding with bit rate 0
- **THEN** the port keeps its previous bit rate

### Requirement: No firmware bit-rate ceiling
The bridge SHALL NOT reject a bit rate. One above what the UART hardware can
generate results in the highest rate the hardware produces, and the host is
not told.

#### Scenario: Bit rate beyond the hardware
- **WHEN** the host configures the port above the UART's maximum rate
- **THEN** the port runs at the hardware's maximum rate and the host receives
  no error

### Requirement: Behavior while not lent
While the function is `swd`, the DUT serial interface SHALL still enumerate.
Bytes the host writes to it SHALL be discarded, and reads SHALL return
nothing.

#### Scenario: Writes are discarded
- **WHEN** the function is `swd` and the host writes `x` to the DUT serial
  interface
- **THEN** nothing appears on the transmit line and the read side stays empty

#### Scenario: Nothing to read
- **WHEN** the function is `swd` and the host reads from the DUT serial
  interface
- **THEN** no bytes are returned

### Requirement: Bounded service
The bridge SHALL move a bounded amount of data per service round of the io
task and SHALL NOT wait for the DUT to accept a byte, for the host to read, or
for the USB stack. The REPL, the control link and the DAP channel SHALL keep
being served while the port is in use.

#### Scenario: Slow host
- **WHEN** the host stops reading the DUT serial interface while a DUT keeps
  sending
- **THEN** the REPL and the control link still answer

#### Scenario: Slow DUT
- **WHEN** the DUT does not accept bytes while the host keeps writing to the
  DUT serial interface
- **THEN** the REPL and the control link still answer

### Requirement: Best effort without accounting
The bridge SHALL apply no flow control and SHALL NOT count or report dropped
bytes. Bytes that arrive while the host has not opened the DUT serial
interface SHALL be discarded.

#### Scenario: Port not open
- **WHEN** the function is `uart`, the host has not opened the DUT serial
  interface, and a sender delivers bytes to the receive line
- **THEN** the host, on opening it afterwards, reads none of those bytes

#### Scenario: Dropped bytes are not counted
- **WHEN** bytes are dropped for any reason
- **THEN** no counter or status in the firmware reports how many

### Requirement: Two kinds of board serial interface
The requirements of this capability that name the DUT serial interface SHALL
govern the interface behind the debug header's two lines, which follows the
`swd`/`uart` function. A board MAY declare a second board serial interface on its
own USB device that is not behind those lines; that interface SHALL be governed
by the board serial interface requirements this capability adds and SHALL NOT
follow the function.

#### Scenario: The debug-line interface keeps the function rules
- **WHEN** the function is `swd` and a host writes `x` to the interface behind the debug lines
- **THEN** nothing appears on those lines and the read side stays empty, as before this change

#### Scenario: A second interface is not the debug-line one
- **WHEN** a board declares a second board serial interface and a host writes to it while the function is `swd`
- **THEN** those bytes reach the pins that interface's channel entry names, and the debug lines are untouched

### Requirement: Board serial interface byte path
A board serial interface SHALL deliver bytes received on the pins its channel
entry names to the host on that interface in the order received, and SHALL
transmit the bytes the host sends on that interface on those pins in the order
sent. It SHALL NOT alter the bytes, SHALL pull its receive pin up so an
unconnected input reads idle, and SHALL NOT drive or reconfigure the debug lines
or another channel's peripheral.

#### Scenario: Pin to host
- **WHEN** an external sender delivers `abc` at the interface's line coding to its receive pin
- **THEN** the host reads `abc` from that interface

#### Scenario: Host to pin
- **WHEN** the host writes `hand` to the board serial interface
- **THEN** those bytes appear on its transmit pin

#### Scenario: Both functions
- **WHEN** the function changes from `swd` to `uart` and back while the interface carries bytes
- **THEN** the interface keeps serving them, and the two debug lines carry only the function in effect

#### Scenario: Nothing connected
- **WHEN** nothing is wired to the interface's receive pin
- **THEN** the host reads no bytes from the board serial interface

### Requirement: Board serial interface line coding
A board serial interface SHALL take its bit rate, data bits, parity and stop bits
from the line coding the host sends on that interface, and SHALL apply 5 to 8
data bits, 1 or 2 stop bits, and no, odd or even parity. Until the host sends
one, it SHALL run at 115200 bit/s with 8 data bits, no parity and 1 stop bit. A
value it cannot produce SHALL leave its previous line coding in effect, and its
coding SHALL be independent of every other interface's.

#### Scenario: Default before any configuration
- **WHEN** the host has sent no line coding since enumeration and an external sender transmits at 115200 bit/s, 8 data bits, no parity, 1 stop bit
- **THEN** the host reads the bytes correctly

#### Scenario: Host sets a non-default coding
- **WHEN** the host configures the interface as 9600 bit/s, 7 data bits, even parity, 1 stop bit and an external sender transmits that way
- **THEN** the host reads the bytes correctly

#### Scenario: Unsupported value keeps the previous coding
- **WHEN** the host sends a line coding with 1.5 stop bits
- **THEN** the interface keeps its previous stop bits

#### Scenario: Zero bit rate keeps the previous coding
- **WHEN** the host sends a line coding with bit rate 0
- **THEN** the interface keeps its previous bit rate

#### Scenario: Coding is independent
- **WHEN** the host configures one board serial interface
- **THEN** every other board serial interface keeps the line coding it had

### Requirement: No board serial interface bit-rate ceiling
A board serial interface SHALL NOT reject a bit rate. One above what its UART
hardware can generate results in the highest rate the hardware produces, and the
host is not told.

#### Scenario: Bit rate beyond the hardware
- **WHEN** the host configures the interface above its UART's maximum rate
- **THEN** the interface runs at the hardware's maximum rate and the host receives no error

### Requirement: Board serial interface service is bounded and best effort
A board serial interface SHALL move a bounded amount of data per service round
and SHALL NOT wait for its lines, for the host or for the USB stack. It SHALL
apply no flow control and SHALL NOT count or report dropped bytes; bytes that
arrive while the host has not opened it SHALL be discarded. The REPL, the control
link, the DAP channel and every other serial interface SHALL keep being served
while it is in use.

#### Scenario: Slow host
- **WHEN** the host stops reading the board serial interface while its lines keep sending
- **THEN** the REPL and the control link still answer

#### Scenario: Slow lines
- **WHEN** the interface's lines do not accept bytes while the host keeps writing
- **THEN** the REPL and the control link still answer

#### Scenario: Port not open
- **WHEN** the host has not opened the board serial interface and a sender delivers bytes to its receive pin
- **THEN** the host, on opening it afterwards, reads none of those bytes

#### Scenario: Dropped bytes are not counted
- **WHEN** bytes are dropped for any reason
- **THEN** no counter or status in the firmware reports how many
