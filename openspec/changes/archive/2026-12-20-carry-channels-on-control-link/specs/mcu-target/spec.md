# Spec Delta

## ADDED Requirements

### Requirement: A control-endpoint UART channel is driven by the board

A channel the board's table declares with transport `uart` and a `control`
endpoint SHALL be driven by one `uart` peripheral instance on the pins the entry
names, SHALL take a stream number no other entry uses, and SHALL NOT add a USB
interface to the board's descriptor. Its bytes SHALL cross the control link as
`control-link`'s stream frames define, and its settings SHALL be applied through
`stream.configure`.

#### Scenario: The channel has no USB interface

- **WHEN** a board's table carries a `uart` channel with a `control` endpoint
- **THEN** the USB descriptor is unchanged, and the entry's declaration carries an endpoint of `type` `control` with a `stream` number no other entry uses

#### Scenario: The debug lines keep their own driver

- **WHEN** a control-endpoint UART channel is open and the DUT serial channel is in the `uart` function
- **THEN** the DUT channel's two lines are driven only by its own peripheral, and the other channel's peripheral drives only the pins its entry names

### Requirement: The pico2 board declares one control-endpoint UART

The `pico2` board SHALL declare one control-endpoint UART channel, `uart:0`, on
the UART its DUT serial channel does not use, with `tx` on GPIO `4` and `rx` on
GPIO `5`, so that the stream path runs on hardware. `instantiate-board-carriers`
replaces that entry with a product document's carrier.

#### Scenario: The peripheral takes the entry's pins

- **WHEN** a host writes to the `uart:0` stream with GPIO `4` wired to GPIO `5`
- **THEN** the bytes leave through pin `4`, return on pin `5` and reach the stream, at the settings the host last configured
