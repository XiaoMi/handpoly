# Spec Delta

## MODIFIED Requirements

### Requirement: The manual names the lazily started commands

The manual SHALL name the commands that start a daemon lazily: `device list`,
`device setup`, `device dump`, `device status`, `call`, `download`, `plugin info`,
and the channel commands `ls`, `read`, `attach` and `send`. It SHALL name `plugin check`
as the one command that needs neither.

#### Scenario: The lazy-start set is stated

- **WHEN** an agent reads the manual's lazy-start paragraph
- **THEN** it finds that set named as the commands that start a daemon when
  none answers

## ADDED Requirements

### Requirement: The manual states the product resolution rule

The manual SHALL state that a board is addressed by its 16-digit `hw_id` or by being the
bench's only board, and that its `dut` is the `model` of the package it publishes. It SHALL
state that `.hand/plugin.json` under the directory the command runs from is used for a board
exactly when its `model` equals the published package's `model`, with `source` `local`
reported then and `source` `board` when the directory holds no local document.

#### Scenario: The rule is in the manual

- **WHEN** `hand --skill` runs
- **THEN** its output names `.hand/plugin.json`, `model`, `hw_id`, `source: local` and
  `source: board`, and states the `model` pairing

### Requirement: The manual states where `.hand/` is read from

The manual SHALL say that a differing `model` fails, and that the directory is the command's
own, so two checkouts see their own documents on one daemon.

#### Scenario: The directory is the command's

- **WHEN** an agent reads the manual's resolution paragraph
- **THEN** it finds that a differing `model` is refused and that the directory is the one the
  command runs from

### Requirement: The manual explains no-UART downloads

The manual SHALL state that a target may omit channel to use no HAND UART, as for SWD.
It SHALL explain that this needs no CH344 or invented port, retains board download ownership
and declared power hooks, rejects port/baud placeholders without a UART, and reports
channel/port as null (text `-`). It SHALL also state that board-source downloads require an
explicit host image.

#### Scenario: SWD does not need a fictitious serial channel

- **WHEN** an agent reads the download workflow in hand --skill
- **THEN** it finds the optional channel/no-UART rule, SWD example, power hooks and null channel/port output

#### Scenario: Board fallback has no host image directory

- **WHEN** an agent reads the board-source download rule
- **THEN** it finds explicit IMAGE required and image failure checked before hooks/programmer

### Requirement: The manual explains explicit download hooks

The manual SHALL describe hooks as explicit per-target declarations. Omission SHALL skip
that hook even when the script defines a conventional function. Targets SHALL share hooks
only by explicitly naming the same function.

#### Scenario: Hooks are explicit for each target

- **WHEN** an agent reads the download hook rules
- **THEN** it finds that pre_download and post_download run only when the selected target declares them, omitted hooks skip, and function-name conventions do not enable them

### Requirement: The manual names `.hand/` and the removed commands

The manual SHALL say that `hand device setup` defaults `--from` to `.hand/plugin.json`,
writes no local binding file, and takes no `--alias`; that the Channel section lists only
`ls`, `read`, `attach` and `send`, channel settings are edited in the document, and every
selector flag is `--device`. Removed commands and flags need not be spelled in the manual.

#### Scenario: Setup and `.hand/` are in the manual

- **WHEN** an agent reads the manual's Device section
- **THEN** it finds `.hand/plugin.json` as the `--from` default and no `--alias`

#### Scenario: The removed command is absent

- **WHEN** an agent reads the manual's Channel section
- **THEN** it finds `ls`, `read`, `send` and `attach` and no `set`, and every selector is
  `--device`
