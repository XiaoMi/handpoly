# Spec Delta

## MODIFIED Requirements

### Requirement: The manual names the lazily started commands

The manual SHALL name the commands that start a daemon lazily: `device list`,
`device setup`, `device dump`, `device status`, `call`, `download`, `plugin info`,
and the channel commands `ls`, `read`, `attach` and `send`.

#### Scenario: The lazy-start set is stated

- **WHEN** an agent reads the manual's lazy-start paragraph
- **THEN** it finds that set named as the commands that start a daemon when
  none answers
