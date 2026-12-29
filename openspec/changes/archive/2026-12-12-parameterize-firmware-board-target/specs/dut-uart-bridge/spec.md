# Spec Delta

## MODIFIED Requirements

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
