# Spec Delta

## MODIFIED Requirements

### Requirement: `channel ls` reads no document

`hand channel ls` SHALL report each bound channel's state from the daemon's own binding and
SHALL read neither the board's package nor the local document. It SHALL list the channels of
the selected board, or of the bench's only board without `--device`.

#### Scenario: A broken package does not change the list

- **WHEN** the selected board's cached package failed validation
- **THEN** `channel ls` answers the board's declared channels with their state and no warning

## REMOVED Requirements

### Requirement: DUT serial port projection

**Reason**: The interface that carries `swd:0` is the bound board's own declaration, which `channel-management` owns; a discovery projection pinned to interface 6 would name an interface a board need not use and has no consumer left.

**Migration**: Attribute `swd:0` from the interface the bound board's baseline declares for it, as `channel-management` requires.
