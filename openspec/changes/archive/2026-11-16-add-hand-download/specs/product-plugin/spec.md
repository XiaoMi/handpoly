## ADDED Requirements

### Requirement: `hand download` renders the document's download block

`hand download [<IMAGE>] [--device <DEVICE>] [--target <TARGET>] [--json]` SHALL run
the `download` block of the product document the selected DUT's configuration names:
it settles every setting locally, borrows the block's channel, renders its argv from
that lease, runs the programmer and reports the result. It SHALL add no IPC method, no
board protocol method and no error kind.

#### Scenario: A product with a download block is flashed

- **WHEN** the selected DUT's document declares a `download` block and its programmer
  can run
- **THEN** the command renders that block's argv, runs it, and reports `exit_code`
  `0` with the facts of the run

#### Scenario: A failure keeps an existing kind

- **WHEN** any step fails
- **THEN** the command reports one of the sixteen existing kinds, writes nothing to
  stdout and exits non-zero

### Requirement: The download arguments are screened before anything is read

The argument parser SHALL reject an `<IMAGE>`, `--device` or `--target` spelled as
the empty string, and an `<IMAGE>` made only of ASCII whitespace, with exit status
`2`. No file, socket or port SHALL be touched before that decision.

#### Scenario: An empty argument exits 2

- **WHEN** `<IMAGE>`, `--device` or `--target` is `""`, or `<IMAGE>` is `" "`
- **THEN** the command exits `2` with no command output

### Requirement: A named target is refused until targets exist

`--target` SHALL be reserved until a later version implements named targets. The
argument parser SHALL accept a non-empty spelling, and the command SHALL refuse it as
`config-invalid` naming the option, before the configuration is read, because this
version's block declares exactly one unnamed download.

#### Scenario: A target is refused

- **WHEN** `--target lock-a` is given
- **THEN** the command fails as `config-invalid` naming `--target`, before any
  `channel.lend` request and without reading a configuration file

### Requirement: A download selects a configured DUT by alias or hardware ID

With `--device`, the command SHALL match the configured alias first and the `hw_id`
second, and a spelling matching neither SHALL fail as `channel-not-found`. An
unconfigured board SHALL NOT be selected, because a download needs a document. A
selection SHALL open no port: with `--device` it SHALL read configuration files only,
and without one it SHALL ask the daemon for the device list at most once, when several
files exist.

#### Scenario: The alias wins over a hardware ID

- **WHEN** `--device` matches one configured alias and also spells another DUT's
  `hw_id`
- **THEN** the aliased DUT is selected

#### Scenario: An unmatched selector fails

- **WHEN** `--device` matches no configured alias and no configured `hw_id`
- **THEN** the command fails as `channel-not-found`, naming the selector

### Requirement: A download without a selector needs one online configured DUT

Without `--device`, exactly one configured DUT SHALL be selected. No configured DUT
SHALL fail as `channel-not-found`. Several SHALL select the single configured DUT the
daemon reports online: none online is `channel-not-found`, more than one is
`channel-attribution-ambiguous`.

#### Scenario: The bench has one configured DUT

- **WHEN** `--device` is omitted and one configuration file exists
- **THEN** that DUT is selected without a device-list request

#### Scenario: Several configured DUTs and one online

- **WHEN** `--device` is omitted, several files exist and one configured board is
  online
- **THEN** that board's DUT is selected

#### Scenario: No single board can be selected

- **WHEN** no configured board is online, or several are and no selector was given
- **THEN** the command fails as `channel-not-found` or
  `channel-attribution-ambiguous`, naming what it found

### Requirement: A download requires the document's download block

The selected DUT's configuration file SHALL name a `plugin` whose document loads, and
that document SHALL declare the `download` block. A missing member, an unreadable or
invalid document and a missing block SHALL each fail as `config-invalid` naming the
file, and the board's published package SHALL NOT be read as a fallback.

#### Scenario: The document declares no block

- **WHEN** the document loads and declares no `download`
- **THEN** the command fails as `config-invalid` naming the document

#### Scenario: The configuration names no document

- **WHEN** the DUT file declares no `plugin`, or the document it names cannot be read
- **THEN** the command fails as `config-invalid` naming the DUT file or the document

### Requirement: The download image is the command's or the document's

The image SHALL be `<IMAGE>` resolved against the working directory when given, else
the block's `image`. When neither is present the command SHALL fail as
`config-invalid` naming the document. The chosen path SHALL be made absolute, and
SHALL exist, be a regular file and be readable; any other answer SHALL fail as
`config-invalid` naming that path.

#### Scenario: The command-line image wins

- **WHEN** `<IMAGE>` is given and the block also declares `image`
- **THEN** `<IMAGE>` is used, resolved against the working directory

#### Scenario: The document's image is used

- **WHEN** `<IMAGE>` is omitted and the block declares `image`
- **THEN** the loader-resolved path is used

#### Scenario: An unusable image is refused

- **WHEN** no image is declared, or the chosen path is absent, not a regular file or
  unreadable
- **THEN** the command fails as `config-invalid` naming the document or that path,
  before any lease request

### Requirement: The download channel and baud rate are the bench's

`download.channel` SHALL resolve to one canonical channel - its canonical spelling,
or the single alias this document's `channels` declares - and the effective
`baud_rate` SHALL be the DUT file's entry, else the document's entry, else 115200,
exactly as the channel loader merges them. The daemon's channel list SHALL carry that
channel for that DUT, and a list without that row SHALL fail as `channel-not-found`.

#### Scenario: An alias resolves to its canonical channel

- **WHEN** `download.channel` is an alias one channel entry declares
- **THEN** the lease names that entry's canonical channel

#### Scenario: The DUT overrides the document's baud rate

- **WHEN** the DUT file's entry and the document's entry both declare `baud_rate`
- **THEN** the DUT file's value becomes `{baud_rate}`

#### Scenario: The bench does not carry the channel

- **WHEN** the channel list has no row for that DUT and channel
- **THEN** the command fails as `channel-not-found` and sends no `channel.lend`

### Requirement: An offline channel is refused before the lease

A channel row reporting `offline` SHALL fail the command as `channel-offline` before
a lease exists, because the programmer cannot open a port no interface provides. A row
reporting `lent` SHALL be left to the lend, which reports `channel-lent`.

#### Scenario: An offline channel is refused before the lease

- **WHEN** the channel row reports `offline`
- **THEN** the command fails as `channel-offline` and sends no `channel.lend`

#### Scenario: A lent channel is the lend's decision

- **WHEN** the channel row reports `lent`
- **THEN** the command sends `channel.lend` and forwards the daemon's refusal

### Requirement: A download holds one lease across its hooks and its programmer

The command SHALL lend one channel with holder `download` and the selected `hw_id`,
render `{port}` from the lease's port and `{baud_rate}` and `{image}` from the settled
values, and use every argument verbatim with no shell and no splitting. It SHALL call
`pre_download` before the child and `post_download` after it, in that order. A hook
SHALL run on the board the lease named, its output SHALL be discarded, and its failure
SHALL stop the download before the child or end it after.

#### Scenario: The whole sequence runs in order

- **WHEN** the block declares both hooks and the programmer exits `0`
- **THEN** the daemon receives `channel.lend`, `device.run` for the pre-hook, then the
  child runs, then `device.run` for the post-hook, then `channel.release`

#### Scenario: A failed pre-hook stops the child

- **WHEN** `device.run` for the pre-hook fails
- **THEN** the programmer does not run and that failure's kind is reported

#### Scenario: A failed child skips the post-hook

- **WHEN** the programmer exits non-zero
- **THEN** no post-hook call is made

### Requirement: The lease is released on every path

The command SHALL release the lease exactly once on every path it reaches after
acquiring it, including every failure it reports. A failed step SHALL keep its own
kind even when the release also fails; a success whose release fails SHALL report that
failure.

#### Scenario: A failing child still releases

- **WHEN** the programmer exits non-zero
- **THEN** the lease is released and the programmer's failure is reported

#### Scenario: A release after success fails

- **WHEN** the programmer succeeded and `channel.release` fails
- **THEN** that failure is reported

#### Scenario: Two failures report the first

- **WHEN** the programmer fails and the release fails too
- **THEN** the programmer's failure is reported

### Requirement: A declared hook runs whether or not the script defines it

A `download` block that declares `pre_download` or `post_download` SHALL have that
name called on the board the lease named, whatever the script contains; a script that
lacks it makes the call fail, and that failure is reported.

#### Scenario: A declared hook always runs

- **WHEN** the block declares `post_download` and the script does not define it
- **THEN** the call is made and its failure is reported

### Requirement: An undeclared hook follows the script's convention

An undeclared hook SHALL be called only when the script contains a line beginning at
column zero with `def pre_download(` or `def post_download(`. It SHALL then be called
by that name, and skipped otherwise, reported as `null` in JSON and `-` in text.

#### Scenario: The convention finds the function

- **WHEN** the block omits `pre_download` and the script defines a top-level
  `def pre_download(`
- **THEN** `pre_download` is called and reported

#### Scenario: The convention skips an absent function

- **WHEN** the block omits `pre_download` and the script defines no top-level
  `def pre_download(`
- **THEN** no pre-hook call is made and `null` is reported

#### Scenario: An indented definition is not top-level

- **WHEN** the only `def pre_download(` in the script is indented
- **THEN** no pre-hook call is made

### Requirement: The programmer runs without a terminal of its own

The child SHALL run with its stdin closed, its stdout and stderr piped and drained
together. In text mode each stream SHALL be copied to the command's stderr as it
arrives; in JSON mode the command SHALL write nothing of either stream until it
prints its object. Both modes SHALL keep at most the
last 1 MiB of each stream.

#### Scenario: Text mode streams progress

- **WHEN** the programmer writes to stdout and stderr and exits `0`
- **THEN** both streams reach the command's stderr as they arrive and the summary
  reaches stdout

#### Scenario: JSON mode captures silently

- **WHEN** `--json` is given and the programmer prints
- **THEN** nothing of that output reaches the terminal before the object, whose
  `stdout` and `stderr` carry it

### Requirement: A programmer that fails is reported with its status

A child that cannot be started SHALL fail as `config-invalid` naming the program. A
child that exits non-zero or dies of a signal SHALL fail as `device-provision-failed`
naming its status and including the kept last 2000 bytes of each non-empty stream, and
no post-hook SHALL run.

#### Scenario: A failing programmer is reported

- **WHEN** the programmer exits `1` after writing an error message
- **THEN** the command fails as `device-provision-failed` carrying the status and that
  message's tail

#### Scenario: A programmer that cannot start is a local fault

- **WHEN** the argv's program does not exist
- **THEN** the command fails as `config-invalid` naming the program and releases the
  lease

### Requirement: A download reports ten fixed members

`--json` SHALL print exactly one object with the string members `dut`, `hw_id`,
`channel`, `port`, `image`, the hook members `pre_download` and `post_download`
(`string` or `null`), the integer `exit_code` `0`, and the captured `stdout` and
`stderr`, each decoded as UTF-8 with invalid sequences replaced, in that order. The default SHALL print those facts as `name: value` lines
with `-` for a skipped hook and without the captured bodies. Nothing SHALL be printed
before the last step succeeded.

#### Scenario: Both modes report the same facts

- **WHEN** one run succeeds and is repeated with `--json`
- **THEN** the text lines and the object name the same DUT, hardware ID, channel,
  port, image, hooks and `exit_code`

#### Scenario: A skipped hook is absent in both modes

- **WHEN** neither hook is resolved
- **THEN** the object carries `null` and the text carries `-` for both

#### Scenario: A failure prints no partial object

- **WHEN** any step fails after the image was settled
- **THEN** stdout stays empty

## MODIFIED Requirements

### Requirement: A plugin failure degrades at load and fails at install

A plugin document that cannot be read SHALL be treated as absent while loading
configuration rather than as a fatal fault: the affected DUT SHALL keep the entries its
own file declares, take built-in defaults for every field those entries omit, and
produce one warning naming the plugin. A command that must run the document SHALL
treat the same failure as fatal and write nothing: `hand device setup` for the template
it installs, and `hand download` for the DUT it selects.

#### Scenario: Plugin disappears after a valid install

- **WHEN** a DUT file references a plugin whose document has since been deleted
- **THEN** `channel ls`, `read`, `attach` and `send` keep answering with that DUT's own entries and built-in defaults, and one warning names the plugin

#### Scenario: Install refuses a broken plugin

- **WHEN** `hand device setup` resolves a template whose plugin document is missing or malformed
- **THEN** it fails as `config-invalid` and writes no file

#### Scenario: Warning is not repeated

- **WHEN** reconciliation keeps failing on the same plugin
- **THEN** that warning appears once until the failure changes or the plugin loads

#### Scenario: A download refuses a broken plugin

- **WHEN** `hand download` selects a DUT whose plugin document cannot be read
- **THEN** it fails as `config-invalid` naming the document, writes nothing to stdout and acquires no lease
