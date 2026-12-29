# Spec Delta

## ADDED Requirements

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
