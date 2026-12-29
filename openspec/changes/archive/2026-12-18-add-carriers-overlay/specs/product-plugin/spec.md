# Spec Delta

## MODIFIED Requirements

### Requirement: Product plugin document

A product plugin's document SHALL be one JSON document named `plugin.json`. A
member the document omits SHALL take no value. A member the loader does not know
SHALL be ignored, at the document's own level and inside a channel entry, so a
document written for a newer host still loads on an older one. `carriers` is
the one exception: a member its entries do not define SHALL fail as
`config-invalid` naming the file, so a mistyped carrier cannot drop a channel's
device silently.

#### Scenario: Document declares a product

- **WHEN** a plugin document declares `model` `lock`, `script` `actions.py` and one `channels` entry at 921600 baud
- **THEN** it validates and that baud rate becomes serial:0's product default

#### Scenario: Unknown members are ignored beside `carriers`

- **WHEN** a plugin document carries a member the loader does not implement, such as `targets`, and declares `carriers`
- **THEN** the document still validates and that member has no effect

#### Scenario: Unknown member inside a carrier entry is refused

- **WHEN** a `carriers` entry carries a member this version does not define, such as `rts`
- **THEN** the document fails as `config-invalid` naming the file and that member

## ADDED Requirements

### Requirement: `carriers` overlays the devices attached to a board

`carriers` MAY carry an array of carrier entries, at most one entry per channel locator,
naming the USB devices that carry a product's channels and are not part of the
board itself. Each entry SHALL carry `channel`, a locator spelled as `control-link` defines,
`kind`, which SHALL be `usb`, a non-zero `vid` and `pid`, and an `interface` number; it MAY
carry a `serial` string of printable ASCII. The merge with a board's own declarations is
`channel-management`'s.

#### Scenario: A document declares an attached device

- **WHEN** a document declares `carriers` with one entry for `serial:0` naming a vendor id, a product id and an interface number
- **THEN** the document validates and the host reports that carrier

#### Scenario: The offline check validates carriers without a board

- **WHEN** `hand plugin check` runs on a document that declares `carriers` and no board is attached
- **THEN** the check validates every carrier entry and reports the package the document would build

#### Scenario: A carrier names a locator beyond today's five

- **WHEN** a document declares `carriers` with one entry for `serial:4` naming a vendor id, a product id and an interface number
- **THEN** the document validates and the host reports that carrier; whether that channel exists is the channels declared for the board, which `channel-management` owns

### Requirement: A carrier declares no channel setting

`carriers` SHALL be independent of `channels`: a carrier entry declares no serial setting
and no alias, and a channel entry's settings SHALL NOT decide a carrier.

#### Scenario: A carrier contributes no setting

- **WHEN** a document declares a carrier for `serial:0` and a `channels` entry for `serial:0` at 921600 baud
- **THEN** the carrier contributes no setting and the channel keeps the entry's baud rate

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

- **WHEN** a `carriers` entry names the channel `uart:0`
- **THEN** the document fails as `config-invalid` naming the file and that value

#### Scenario: A carrier with a zero identifier

- **WHEN** a `carriers` entry declares a vendor id or a product id of `0`
- **THEN** the document fails as `config-invalid` naming the file and that entry

#### Scenario: Two entries for one channel

- **WHEN** `carriers` declares `serial:0` twice
- **THEN** the document fails as `config-invalid` naming the file and that locator
