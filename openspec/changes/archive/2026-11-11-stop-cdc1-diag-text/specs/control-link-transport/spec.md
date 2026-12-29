# Spec Delta

## ADDED Requirements

### Requirement: No unframed output on the control link

The firmware SHALL NOT write anything to the control link except as part of a
message of the wire format owned by the `hand` repository's `control-link`
capability. While that format has no firmware implementation, the firmware SHALL
write nothing to the link: a diagnostic sample SHALL be held in firmware memory
rather than sent as text.

#### Scenario: Diagnostics stay off the link

- **WHEN** the firmware takes its once-per-second diagnostic sample and a host has the control port open
- **THEN** the host reads no bytes from that port

#### Scenario: The sample is readable without the link

- **WHEN** firmware code needs the sampled counters
- **THEN** it reads them from the most recent sample in firmware memory, without a byte crossing the control link
