# Spec Delta

## Purpose

Publishes one self-contained, agent-facing manual of the `hand` CLI, so an
agent reads a single document instead of re-discovering the command tree,
output contracts and platform behavior from per-command help.

## ADDED Requirements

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
`device setup`, `device status`, `call`, `download`, `plugin info`, and the
channel commands `ls`, `read`, `attach` and `send`.

#### Scenario: The lazy-start set is stated

- **WHEN** an agent reads the manual's lazy-start paragraph
- **THEN** it finds that set named as the commands that start a daemon when
  none answers

### Requirement: The help points an agent at the manual

`hand --help` SHALL include a pointer telling an agent to run `hand --skill`.

#### Scenario: An agent starts at the help

- **WHEN** `hand --help` runs
- **THEN** its output contains `hand --skill`