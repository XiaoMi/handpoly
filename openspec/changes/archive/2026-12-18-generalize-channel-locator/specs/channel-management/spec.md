# Spec Delta

## MODIFIED Requirements

### Requirement: Canonical channels and aliases

Every bound board SHALL expose the locators it has, in the locator order `control-link`
defines, and no locator it does not have. The cached manifest MAY give an ordinary channel
command an alias and serial settings in its entry for that channel.

#### Scenario: Unconfigured board

- **WHEN** a board with no valid package is bound
- **THEN** its channels are available with default serial settings and buffer capacities

#### Scenario: Alias resolves

- **WHEN** the cached manifest's entry assigns alias `burn` to `serial:0`
- **THEN** ordinary channel commands accepting `burn` operate on `serial:0` and report the canonical name in their results

#### Scenario: Settings without an alias

- **WHEN** a channel entry overrides only `baud_rate` and omits `alias`
- **THEN** the override is valid and the listed channel retains a null alias

#### Scenario: Plugin supplies the alias

- **WHEN** the cached manifest declares `com` for `serial:0`
- **THEN** an ordinary channel command accepting `com` resolves it to `serial:0` for that board

#### Scenario: The serial channel takes an alias

- **WHEN** the cached manifest's entry gives `swd:0` the alias `console`
- **THEN** ordinary channel commands accepting `console` resolve to `swd:0` and report the canonical name in their results

#### Scenario: A well-formed locator beyond the board's channels

- **WHEN** a command names `serial:4` on a board that has `serial:0` through `serial:3` and `swd:0`
- **THEN** the command fails as `channel-not-found` and the failure names the locators the board has

#### Scenario: A malformed locator is refused

- **WHEN** a command names `serial:00`
- **THEN** the command fails as `channel-not-found` and addresses no channel

#### Scenario: An alias for a channel the board lacks

- **WHEN** the resolved document gives `serial:4` the alias `burn` and a command names `burn`
- **THEN** the command fails as `channel-not-found` and names the locators the board has

### Requirement: Channel listing

When a board is bound, `hand channel ls [--device <DEVICE>] [--json]` SHALL report one row
per channel the bound board has, in the locator order `control-link` defines, with `dut`,
`channel`, `alias`, `transport`, and `state`. The table headers SHALL be `DUT`, `CHANNEL`,
`ALIAS`, `TRANSPORT`, and `STATE`. `dut` SHALL be the package's `model` when the board
publishes a valid package, else its `hw_id`. No `warning` member SHALL be emitted, because
the command reads no document.

#### Scenario: JSON listing

- **WHEN** `hand channel ls --json` succeeds
- **THEN** stdout is one object whose sole member is a `channels` array, aliases use `null` when
  absent, transport is `serial`, and rows run in locator order over the board's channels

#### Scenario: Configuration warning in text mode

- **WHEN** the bound board's resolution fails and `hand channel ls` runs without `--json`
- **THEN** stderr carries no warning and stdout carries only the table, because the list reads no document

#### Scenario: Configuration warning in JSON mode

- **WHEN** the bound board's resolution fails and `hand channel ls --json` runs
- **THEN** the object has no `warning` member and `channels` lists the board's channels

#### Scenario: Plugin degradation warning in JSON mode

- **WHEN** the board's package is `Invalid` and `hand channel ls --json` runs
- **THEN** the object has no `warning` member and the rows carry `dut` equal to the board's `hw_id`

#### Scenario: Plugin degradation warning in text mode

- **WHEN** the board's package is `Invalid` and `hand channel ls` runs without `--json`
- **THEN** one table goes to stdout with `hw_id` in the `DUT` column and stderr carries no notice

#### Scenario: No warning when the configuration is valid

- **WHEN** the board's resolution succeeds
- **THEN** the object has no `warning` member, not even `null`, and stderr carries no notice

#### Scenario: Lent listing

- **WHEN** a channel is lent and no discovery or attribution failure blocks listing
- **THEN** its existing `state` field is `lent` and no lease, holder, token, or port field is added

#### Scenario: Nothing has been bound

- **WHEN** no HAND board is online and no earlier binding exists
- **THEN** the list is empty, human output says no channels were found, JSON is `{"channels":[]}`, and the command exits `0`

### Requirement: DUT serial channel settings
Every `swd:` locator SHALL take the serial settings, the alias and the ring capacity of any other channel from the product document, except that its flow control SHALL be `none`: a document whose entry for a `swd:` locator declares any other flow control SHALL fail validation as `config-invalid` naming the document and flow control.

#### Scenario: Flow control is refused in a product document

- **WHEN** a product document's entry for a `swd:` locator declares `flow_control` `software` or `hardware`
- **THEN** the document fails validation as `config-invalid` naming the document and flow control

#### Scenario: Invalid cached package falls back to built-in defaults

- **WHEN** the cached manifest's `swd:0` entry declares `flow_control` `software`
- **THEN** the package fails validation, the board binds with the built-in defaults, and a document-dependent command fails as `config-invalid` naming the package path

#### Scenario: Product default applies

- **WHEN** the cached manifest declares 921600 baud for `swd:0`
- **THEN** `swd:0` opens at bind time at 921600 with its other fields at their built-in defaults

#### Scenario: Other settings apply unchanged

- **WHEN** the resolved document's `swd:0` entry declares 7 data bits, even parity and 2 stop bits
- **THEN** `swd:0` opens with those values
