# Spec Delta

## MODIFIED Requirements

### Requirement: GPIO id whitelist derived from the board descriptor
`machine.Pin` SHALL accept exactly the target board's unreserved integer GPIO
ids in `0..gpio_count-1` (`12–15` and `20–47` on `hand_rp2354b`), derived from
the board's declared pad count minus all pins claimed by board rails, muxes,
and reserved nets.

#### Scenario: Lowest open pin is accepted
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(12, machine.Pin.IN)`
- **THEN** the pin is constructed without error

#### Scenario: Pad above the A-package range is accepted
- **WHEN** a REPL script on `hand_rp2354b` evaluates
  `machine.Pin(32, machine.Pin.IN)`
- **THEN** the pin is constructed without error, GPIO32 being one of the pads
  the RP2354B bank adds over the 30-pad package

#### Scenario: A pin a board's static channel drives is refused
- **WHEN** a REPL script on `pico2` evaluates `machine.Pin(4, machine.Pin.OUT)`,
  GPIO4 being the transmit pin of the board's static `serial:0` channel
- **THEN** a `ValueError` naming the id is raised, the message reports the id as
  reserved by the board, and the channel's line is not reconfigured
