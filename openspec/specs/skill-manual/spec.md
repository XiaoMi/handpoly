# skill-manual Specification

## Purpose

Publishes one self-contained, agent-facing manual of the `hand` CLI, so an
agent reads a single document instead of re-discovering the command tree,
output contracts and platform behavior from per-command help.

## Requirements

### Requirement: `hand --skill` prints the agent manual

`hand --skill` SHALL print one Markdown manual for agents to stdout and exit
`0`. The manual is part of the build: two runs of the same build SHALL print
byte-identical output, on every supported host, with nothing on stderr.

#### Scenario: An agent asks for the manual

- **WHEN** `hand --skill` runs
- **THEN** stdout carries one Markdown document, stderr is empty, and the exit
  status is `0`

#### Scenario: The manual is fixed for a build

- **WHEN** `hand --skill` runs twice from the same build, in different working
  directories or environments
- **THEN** both runs print byte-identical stdout

### Requirement: The manual needs no daemon, state or hardware

`hand --skill` SHALL succeed without probing or starting a daemon, without
resolving or creating any state or runtime directory, and without enumerating
hardware.

#### Scenario: No daemon exists

- **WHEN** `hand --skill` runs on a host where no daemon is running
- **THEN** it prints the manual and exits `0`, and no daemon is running
  afterwards

#### Scenario: The state location is unusable

- **WHEN** `hand --skill` runs with a state or runtime directory location that
  other commands would refuse
- **THEN** it still prints the manual and exits `0`, because it resolves no
  such location

### Requirement: `--skill` stands alone

The argument parser SHALL reject `--skill` combined with any subcommand, with
exit status `2` before any work starts. An invocation with neither a
subcommand nor `--skill` SHALL keep the same rejection diagnostic and exit
status `2` the parser gives today.

#### Scenario: A subcommand beside the flag

- **WHEN** `hand --skill daemon status` runs
- **THEN** it exits `2` with the parser's diagnostics, stdout carries no
  manual, and no daemon is contacted

#### Scenario: Nothing requested

- **WHEN** `hand` runs with no arguments
- **THEN** it exits `2` with the parser's diagnostics, as it does today

### Requirement: The manual covers the CLI an agent drives

The manual SHALL name every command group the top-level help lists, other
than the implicit `help` subcommand, state the output contract (`--json`
where a command offers it, payload-only stdout), the exit statuses (`0`, `1`,
`2`, and `attach`'s signal and console-event exits), the structured stderr
error object, and the `channel attach` behavior on both Unix and Windows.

#### Scenario: Every command group is findable

- **WHEN** the top-level help lists a command group other than the implicit
  `help` subcommand
- **THEN** the manual names that group

#### Scenario: The contracts are stated

- **WHEN** an agent reads the manual
- **THEN** it finds the `--json` convention, the exit statuses including
  `attach`'s `128 + signal` on Unix and the platform's own status on a Windows
  console event, and the `kind`/`message`/`hint` error object on stderr

#### Scenario: Both hosts' attach behavior is described

- **WHEN** an agent on either host reads the manual's `attach` section
- **THEN** it finds what the channel-management attachment requirements fix
  for that host, the escape prefix and how input ends the attachment included

### Requirement: The manual names the lazily started commands

The manual SHALL name the commands that start a daemon lazily: `device list`,
`device setup`, `device dump`, `device status`, `call`, `download`, `plugin info`,
and the channel commands `ls`, `read`, `attach` and `send`. It SHALL name `plugin check`
as the one command that needs neither.

#### Scenario: The lazy-start set is stated

- **WHEN** an agent reads the manual's lazy-start paragraph
- **THEN** it finds that set named as the commands that start a daemon when
  none answers

### Requirement: The help points an agent at the manual

`hand --help` and `hand -h` SHALL show `Hardware Automation aNd Debugger` and, directly under it and above the `Usage:` section with a blank line on each side, an instruction for AI agents to run `hand --skill` once before other `hand` commands. The trailing `Agent? Run: hand --skill` line SHALL be absent and the human-oriented command summary in `after_help` SHALL stay unchanged. Bare `hand` SHALL keep exiting `2` with this help text on stderr, empty stdout and no `error:` line.

#### Scenario: An agent starts at the help

- **WHEN** `hand --help` or `hand -h` runs
- **THEN** stdout contains `Hardware Automation aNd Debugger` followed by a blank line and then the three-line block ``AI agents: Run `hand --skill` once before other `hand` commands.\nIt is offline and side-effect-free. One read gives this build's full manual\n(workflows, `--json`/error contracts, platform rules) instead of `--help` exploration.`` separated by a blank line from `Usage:` below, and neither `Agent? Run: hand --skill` nor `HAND PC SDK command line` appears

#### Scenario: Bare hand keeps its rejection contract

- **WHEN** `hand` runs with no arguments
- **THEN** it exits `2` with empty stdout and help text on stderr (matching `--help` after executable-name normalization) that carries the AI-agent block above `Usage:`, with no `error:` line

#### Scenario: The --skill option help tells agents to run it first

- **WHEN** `hand --help` runs
- **THEN** the `--skill` entry reads `Print the complete offline agent manual (agents: run this first)`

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

### Requirement: The manual explains call arguments and shell quoting

The manual SHALL state that `hand call <FUNCTION> [ARGS]... [--device <DEVICE>] [--json]` accepts positional scalar arguments, describe the scalar inference rules (`true`/`True`, `false`/`False`, `null`/`None`, `0x` hex, JSON numbers without leading zeros, `"..."` JSON string literals, and bareword strings), and show `--` for hyphenated arguments and how to quote explicit string literals across POSIX and Windows shells.

#### Scenario: An agent reads the Call section

- **WHEN** `hand --skill` runs
- **THEN** its Call section documents `hand call <FUNCTION> [ARGS]...`, the scalar inference rules, `--` for flag-like arguments, and the quoting spellings for passing explicit string literals in POSIX shells, PowerShell and `cmd.exe`

### Requirement: The manual states how a board declares its channels

The manual SHALL state that a board declares the channels it carries, that a locator
names a logical channel rather than a USB device, that a locator's word names the
channel and decides nothing else, and that the daemon binds only the channels the board
declares. It SHALL state that a channel's `transport` says what protocol its bytes speak
and that the host also reports its `port`, its OS serial port name or `null`. It SHALL state that the
host keeps no per-board file of its own.

#### Scenario: The locator wording is free of devices

- **WHEN** an agent reads the manual's channel section
- **THEN** it finds that a locator names a channel of the board and that no device model is named as the locator

#### Scenario: The word decides nothing

- **WHEN** an agent reads the manual's channel section
- **THEN** it finds that a locator's word names the channel and that no setting rule or behavior follows from it

#### Scenario: No host-side per-board file is promised

- **WHEN** an agent reads the manual
- **THEN** it finds that the host keeps no per-board file of its own

#### Scenario: The port a channel reports

- **WHEN** an agent reads the manual's channel section
- **THEN** it finds that, alongside the channel's name, state and throughput rate, the host reports its `port` as the OS serial port name that carries it when it has one and `null` otherwise, and that a `port` name is mapping information rather than a promise that an external tool may open that port while the daemon captures it

#### Scenario: The listing's port column is described

- **WHEN** an agent reads the manual's `channel ls` paragraph
- **THEN** it finds the `PORT` column named, OS spellings such as `COM5`, `/dev/ttyUSB0` and `/dev/ttyACM1`, and `-` for a channel with no dedicated OS serial port

### Requirement: The manual states how a document overlays carriers

The manual SHALL state that a product document's `carriers` member names what carries a
channel the board's own description does not declare: an `attached` USB device wired in
when the product was packaged, or a `board` peripheral the firmware instantiates on pins
the entry names. The manual SHALL NOT name an endpoint, a stream or the control link.

#### Scenario: The overlay is documented

- **WHEN** an agent reads the manual
- **THEN** it finds the `carriers` member of the product document, what an `attached` entry and a `board` entry each carry, and that `hand device setup` publishes it

#### Scenario: No internal term leaks

- **WHEN** an agent reads the manual
- **THEN** it finds no `endpoint`, `stream` or control-link wording in the carriers or channel sections

### Requirement: The manual states what each carrier kind carries and when it applies

The manual SHALL state what each kind of entry carries, that a `board` entry takes effect
at the board's next boot and is refused when its pins or peripheral are unavailable, that
a refusal is reported by the commands that need the document, and that `hand device setup`
publishes the document to the board.

#### Scenario: A board carrier's limits are documented

- **WHEN** an agent reads the manual
- **THEN** it finds that a `board` entry takes effect at the next boot, that the board refuses it when its pins or peripheral are unavailable, and that such a channel cannot be handed to an external tool
