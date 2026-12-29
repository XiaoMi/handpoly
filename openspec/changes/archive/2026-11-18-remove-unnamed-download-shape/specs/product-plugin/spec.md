## ADDED Requirements

### Requirement: The download block declares targets

`download` SHALL declare `targets`, a non-empty array of objects. Each element is one target:
it SHALL carry `name`, `channel` and `command` and MAY carry `image`, `pre_download` and
`post_download`, each judged by this spec's rule for that member. Every other member of the
block is ignored.

#### Scenario: Two targets validate

- **WHEN** `download.targets` declares `boot` and `app`, each with its own channel and command
- **THEN** the document validates and the loader reports both targets in declaration order

#### Scenario: A target is complete on its own

- **WHEN** a target declares `channel` `serial:0` and `command` `["prog"]` while the block declares nothing else
- **THEN** that target carries exactly those values, with no member taken from the block

#### Scenario: An unknown member of the block is ignored

- **WHEN** the block declares `targets` and a member this version does not implement, such as
  `channel` or `erase`
- **THEN** the document still validates and that member has no effect

#### Scenario: The block declares no targets

- **WHEN** the block declares no `targets`
- **THEN** the document fails as `config-invalid` naming the document and `targets`

#### Scenario: Unknown member inside a target is ignored

- **WHEN** a target carries a member this version does not implement, such as `erase`
- **THEN** the document still validates and that member has no effect

#### Scenario: A target's channel follows the rule

- **WHEN** a target declares `channel` `probe` and no entry of this document declares that alias
- **THEN** the document fails as `config-invalid`, naming the document and `probe`

### Requirement: A download selects the declared target

`hand download` SHALL select the declared target whose `name` matches `--target` exactly, and
an unknown spelling SHALL fail as `config-invalid` naming the option and listing the declared
names. Without `--target`, exactly one declared target SHALL be selected, and several SHALL
fail as `config-invalid` listing them. The selection SHALL precede the image, the channel and
every lease request.

#### Scenario: An explicit target is selected

- **WHEN** the document declares `boot` and `app` and `--target app` is given
- **THEN** the run uses `app`'s channel, command, image and hooks, and reports `app`

#### Scenario: One declared target needs no flag

- **WHEN** the document declares exactly one target and `--target` is omitted
- **THEN** that target is selected and reported

#### Scenario: Several declared targets need a choice

- **WHEN** the document declares two targets and `--target` is omitted
- **THEN** the command fails as `config-invalid`, naming both targets, before any
  `channel.lend` request and before any port is opened

#### Scenario: An unknown target is refused

- **WHEN** `--target nope` is given and the document declares `boot` and `app`
- **THEN** the command fails as `config-invalid`, naming `--target` and listing
  `boot` and `app`, without sending a request

#### Scenario: Target names match exactly

- **WHEN** the document declares `app` and `--target APP` is given
- **THEN** the command fails as `config-invalid`, because no target is named `APP`

#### Scenario: Selection precedes the image

- **WHEN** `--target nope` is given and the selected image path does not exist
- **THEN** the command fails naming the target, before the image is inspected or any
  lease is requested

### Requirement: A download reports eleven members

`--json` SHALL print one object whose members, in order, are: strings `dut` and `hw_id`; the
selected `target` name as a string; strings `channel`, `port` and `image`; hooks
`pre_download` and `post_download` (`string` or `null`); integer `exit_code`; then `stdout`
and `stderr`, decoded lossily as UTF-8. The default SHALL print those facts as `name: value`
lines, `-` only for a skipped hook, without the captured bodies. Nothing SHALL print before
the last step succeeds.

#### Scenario: Both modes report the same facts

- **WHEN** one run succeeds and is repeated with `--json`
- **THEN** the text lines and the object name the same DUT, hardware ID, target,
  channel, port, image, hooks and `exit_code`

#### Scenario: A skipped hook is absent in both modes

- **WHEN** neither hook is resolved
- **THEN** the object carries `null` and the text carries `-` for both

#### Scenario: A named target reaches the report

- **WHEN** `--target app` selects the target named `app`
- **THEN** the object carries `"target": "app"` third and the text carries
  `target: app`

#### Scenario: A failure prints no partial object

- **WHEN** any step fails after the image was settled
- **THEN** stdout stays empty

## MODIFIED Requirements

### Requirement: The download channel names a canonical channel or an alias this document declares

A target's `channel` SHALL be a required string naming `serial:0` through `serial:3` or an
alias exactly one entry of this document's own `channels` declares - never a DUT file's - and
that alias SHALL be one the channel loader accepts. Any other string, an alias more than one
entry declares and an alias the loader refuses SHALL fail as `config-invalid` naming the
document and the name.

#### Scenario: The channel is canonical

- **WHEN** a target's `channel` is `serial:2`
- **THEN** the document validates whether or not its `channels` array declares serial:2

#### Scenario: The channel is an alias this document declares

- **WHEN** a `channels` entry declares `alias` `probe` and a target's `channel` is `probe`
- **THEN** the document validates and that entry's channel is the one the target names

#### Scenario: The name is neither

- **WHEN** a target's `channel` is `probe` and no entry of this document declares that alias
- **THEN** the document fails as `config-invalid`, naming the document and `probe`

#### Scenario: The channel is not a usable alias

- **WHEN** a target's `channel` is `""`, `" "` or `serial:7`, and an entry declares that alias
- **THEN** the document fails as `config-invalid` naming the document, because the channel loader
  refuses that alias

#### Scenario: Two entries declare the same alias

- **WHEN** two `channels` entries declare `alias` `probe` and a target's `channel` is `probe`
- **THEN** the document fails as `config-invalid`, naming the document and the repeated alias

#### Scenario: A bench renames the alias

- **WHEN** a DUT file's entry overrides the alias of the channel whose entries declare `probe`
- **THEN** a target's `channel` `probe` still validates and still names that channel

### Requirement: The download command is an argv template

A target's `command` SHALL be required and SHALL be a non-empty array of strings used
verbatim as argv. Its first element SHALL be neither empty nor all ASCII whitespace; a later
element MAY be empty. Each element MAY carry `{port}`, `{baud_rate}` and `{image}`, repeated or
in any element. An unpaired `{` or `}`, or a placeholder naming anything else, SHALL fail as
`config-invalid` naming the document.

#### Scenario: A valid command template

- **WHEN** `command` is `["esptool.py", "--port", "{port}", "write_flash", "0x0", "{image}"]`
- **THEN** the document validates and the command is carried verbatim

#### Scenario: The command is empty

- **WHEN** `command` is `[]`, absent, or its first element is `""` or all ASCII whitespace
- **THEN** the document fails as `config-invalid` naming the document

#### Scenario: An element after the first is empty

- **WHEN** `command` is `["prog", ""]`
- **THEN** the document validates, because an empty argument is legitimate

#### Scenario: An unknown placeholder

- **WHEN** an element carries `{baud}` or `{Image}`
- **THEN** the document fails as `config-invalid`, naming the document and the placeholder

#### Scenario: Braces do not pair

- **WHEN** an element carries `{port` or `port}`
- **THEN** the document fails as `config-invalid` naming the document

### Requirement: The download image resolves against the document and is not read

A target's `image` SHALL be optional; when declared it SHALL be non-empty, neither all ASCII
whitespace nor absolute, and SHALL resolve against the document's directory as `script` does,
though it MAY leave it. The loader, `hand plugin check` and `hand device setup` SHALL NOT
require it to exist, because the firmware may not be built yet or a later download may name
another image. An image SHALL never be a package section.

#### Scenario: A relative image resolves

- **WHEN** `image` is `../fw/app.bin`, which need not exist
- **THEN** the document validates and the loader reports it resolved against the document's directory

#### Scenario: The image is absolute

- **WHEN** `image` is `/tmp/app.bin`
- **THEN** the document fails as `config-invalid` naming the document and the path

#### Scenario: The image is empty

- **WHEN** `image` is `""` or only ASCII whitespace
- **THEN** the document fails as `config-invalid` naming the document

#### Scenario: A missing image does not fail the check

- **WHEN** `hand plugin check` validates a document whose `image` names a file that does not exist
- **THEN** the check succeeds and reports the package that document's own bytes build

### Requirement: The download hooks are identifiers

A target's `pre_download` and `post_download` SHALL be optional. When declared, each SHALL
match `[A-Za-z_][A-Za-z0-9_]*`; any other string SHALL fail as `config-invalid` naming the
document and the member. The loader SHALL NOT resolve either name in the script: a hook the
script does not define belongs to the command that runs it, not to the document. An omitted
hook SHALL take no value.

#### Scenario: Both hooks are identifiers

- **WHEN** `pre_download` is `prepare` and `post_download` is `_verify2`
- **THEN** the document validates and the loader reports both names

#### Scenario: A hook is not an identifier

- **WHEN** `pre_download` is `2prepare`, `pre download` or empty
- **THEN** the document fails as `config-invalid`, naming the document and `pre_download`

#### Scenario: A hook the script does not define

- **WHEN** `post_download` names a function the script does not define
- **THEN** the document still validates, because resolving a hook belongs to a download

### Requirement: A download requires the document's download block

The selected DUT's configuration file SHALL name a `plugin` whose document loads, and that
document SHALL declare the `download` block with `targets`. A missing member, an unreadable or
invalid document, a missing block and a block without `targets` SHALL each fail as
`config-invalid` naming the DUT file or the document, and the board's published package
SHALL NOT be read as a fallback.

#### Scenario: The document declares no block

- **WHEN** the document loads and declares no `download`
- **THEN** the command fails as `config-invalid` naming the document

#### Scenario: The configuration names no document

- **WHEN** the DUT file declares no `plugin`, or the document it names cannot be read
- **THEN** the command fails as `config-invalid` naming the DUT file or the document

#### Scenario: The block declares no targets

- **WHEN** the document declares `download` but no `targets`
- **THEN** the command fails as `config-invalid`, naming the document

### Requirement: `hand download` renders the document's download block

`hand download [<IMAGE>] [--device <DEVICE>] [--target <TARGET>] [--json]` SHALL run
the `download` block of the product document the selected DUT's configuration names:
it settles every setting locally, borrows the selected target's channel, renders its
argv from that lease, runs the programmer and reports the result. It SHALL add no IPC
method, no board protocol method and no error kind.

#### Scenario: A product with a download block is flashed

- **WHEN** the selected DUT's document declares a `download` block and its programmer
  can run
- **THEN** the command renders that block's argv, runs it, and reports `exit_code`
  `0` with the facts of the run

#### Scenario: A failure keeps an existing kind

- **WHEN** any step fails
- **THEN** the command reports one of the sixteen existing kinds, writes nothing to
  stdout and exits non-zero

## REMOVED Requirements

### Requirement: The download block declares named targets

**Reason**: The design is unreleased and starts fresh with one shape; a requirement that
defines targets as the unnamed block plus a name no longer states anything.

**Migration**: None needed - no released document exists. State the shape as `targets`.

### Requirement: The two download shapes are exclusive

**Reason**: One shape exists, so there is nothing to be exclusive with.

**Migration**: None needed - no released document exists.

### Requirement: A download selects one declared target

**Reason**: Replaced by `A download selects the declared target`, the same selection without
the unnamed-document refusal.

**Migration**: None needed - `--target <NAME>` keeps its meaning.

### Requirement: A download reports eleven fixed members

**Reason**: Replaced by `A download reports eleven members`, where `target` is always a
string; the `null` case existed only for the unnamed shape.

**Migration**: None needed - no released reader exists.
