# Spec Delta

## MODIFIED Requirements

### Requirement: A carrier entry that breaks a rule is refused

A `carriers` entry SHALL NOT name a value that is not a channel locator, SHALL NOT declare
a channel of the board's own USB device, SHALL NOT carry a zero vendor or product id and
SHALL NOT carry a member of another type. A document whose entry breaks one of these
rules SHALL fail as `config-invalid` naming the file and the entry.

#### Scenario: A carrier names the board's own device

- **WHEN** a `carriers` entry declares `kind` `self`
- **THEN** the document fails as `config-invalid` naming the file and that entry

#### Scenario: A carrier names the board's own vendor and product

- **WHEN** a `carriers` entry declares the vendor id `0x2e8a` and the product id `0x0009`
- **THEN** the document fails as `config-invalid` naming the file and that entry

#### Scenario: A carrier that is not a locator

- **WHEN** a `carriers` entry names the channel `serial:00`
- **THEN** the document fails as `config-invalid` naming the file and that value

#### Scenario: A carrier of an unknown kind

- **WHEN** a `carriers` entry declares `kind` `board`, or any value other than `usb`
- **THEN** the document fails as `config-invalid` naming the file and that value

#### Scenario: A carrier with a zero identifier

- **WHEN** a `carriers` entry declares a vendor id or a product id of `0`
- **THEN** the document fails as `config-invalid` naming the file and that entry

#### Scenario: Two entries for one channel

- **WHEN** `carriers` declares `serial:0` twice
- **THEN** the document fails as `config-invalid` naming the file and that locator

### Requirement: The download channel names a canonical channel or an alias this document declares

A target's `channel` SHALL be optional; omission SHALL mean no HAND UART. When present it
SHALL be a string naming a channel locator — spelled as `control-link` defines — or one
accepted alias declared by exactly one entry of this document's `channels`. Any other value
or repeated/refused alias SHALL fail as `config-invalid` naming the document and value.
Top-level channel entries SHALL NOT imply a target UART when its channel is absent.

#### Scenario: The channel is canonical

- **WHEN** a target's channel is `serial:2`
- **THEN** it validates whether or not this document's entries include serial:2

#### Scenario: The channel is a locator beyond today's five

- **WHEN** a target's channel is `serial:4`
- **THEN** it validates whether or not this document's entries include `serial:4`

#### Scenario: The channel is an alias this document declares

- **WHEN** this document declares alias `probe` on one channel and the target names `probe`
- **THEN** it validates and names that entry's canonical channel

#### Scenario: The name is neither

- **WHEN** a target names `probe` and this document declares no such alias
- **THEN** it fails as `config-invalid` naming the document and `probe`

#### Scenario: The channel is not a usable alias

- **WHEN** channel is empty, whitespace, `serial:00`, `uart:0:1`, null or another non-string
- **THEN** it fails as `config-invalid` naming the document, even if an entry claims the refused alias

#### Scenario: Two entries declare the same alias

- **WHEN** two entries declare `probe` and the target names it
- **THEN** it fails as `config-invalid` naming the document and repeated alias

#### Scenario: A bench renames the alias

- **WHEN** a matching local document uses `console` where the cached document uses `probe`
- **THEN** the local target resolves only through its own document; no cached/host alias override is applied

#### Scenario: No channel is intentional

- **WHEN** a valid target omits channel while top-level entries describe UARTs
- **THEN** it validates and uses none of those UARTs

#### Scenario: The channel is the DUT serial port

- **WHEN** a target's `channel` is `swd:0`
- **THEN** the document validates whether or not its `channels` array declares `swd:0`
