# Spec Delta

## ADDED Requirements

### Requirement: A Windows console is not held raw

On Windows, `channel attach` SHALL NOT read or change its console input mode and SHALL NOT install
handlers for console control events. Stdin SHALL reach the channel byte-exact with no escape prefix,
`--record` and JSONL output SHALL be unchanged, console interrupts SHALL keep the platform's own
behaviour rather than being delivered to the channel as data, and the attachment SHALL end when
stdin ends or when the daemon closes the connection.

#### Scenario: Console input mode is untouched

- **WHEN** `channel attach` runs on Windows with stdin on a console
- **THEN** no console input mode is read or changed, and the bytes the console delivers are forwarded to the channel as they arrive

#### Scenario: Console interrupt is not channel data

- **WHEN** the user presses `Ctrl-C` in a Windows console while attached
- **THEN** the console's own interrupt handling applies to the process and no `0x03` byte is sent as though the user had typed it into the channel

#### Scenario: No escape prefix on Windows

- **WHEN** the bytes read on Windows include `0x01`, alone or followed by any other byte including `Ctrl-C`
- **THEN** every one of those bytes reaches the channel unchanged, because no prefix is reserved and no escape sequence ends the attachment

#### Scenario: End of input ends the attachment

- **WHEN** stdin reaches end of file on Windows
- **THEN** the attachment detaches through its ordinary close path and the process exits `0`; because the transport has no half-close, the client closes the connection, so bytes the daemon would send after that point are not delivered
