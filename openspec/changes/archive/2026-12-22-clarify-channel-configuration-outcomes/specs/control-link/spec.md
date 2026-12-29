# Spec Delta

## MODIFIED Requirements

### Requirement: Stream configuration

`stream.configure` SHALL take `stream` followed by flat transport settings named
and spelled as `channel-management` defines for document channels. Undefined
members or out-of-range values SHALL fail as `invalid-params` naming the member,
with previous settings unchanged. A UART `baud_rate` above the maximum its
peripheral can produce from its own clock SHALL fail as `invalid-params` naming
`baud_rate`, preserving the entire previous configuration.

#### Scenario: Settings the transport does not define

- **WHEN** a host sends `stream.configure` for a UART stream whose members carry `clock_hz`
- **THEN** the answer is `invalid-params` naming `clock_hz`, and the stream's bit rate is unchanged

#### Scenario: A bit rate beyond the hardware

- **WHEN** a host sends `stream.configure` for a UART stream with a `baud_rate` above the highest rate the peripheral can produce from its own clock
- **THEN** the board refuses the request as `invalid-params` naming `baud_rate`, and the stream's previous configuration stays in effect instead of silently running at the highest rate
