## RENAMED Requirements

- FROM: `### Requirement: A named target is refused until targets exist`
- TO: `### Requirement: A download selects one declared target`
- FROM: `### Requirement: A download reports ten fixed members`
- TO: `### Requirement: A download reports eleven fixed members`

## ADDED Requirements

### Requirement: The download block declares named targets

`download` MAY declare `targets`, a non-empty array of objects. Each element is one
target: the unnamed block's settings plus `name`, so it SHALL carry `name`, `channel`
and `command` and MAY carry `image`, `pre_download` and `post_download`, each judged
by the unnamed block's rule for it. The unnamed shape SHALL be one target without a
name, and no member SHALL be inherited from the block.

#### Scenario: Two targets validate

- **WHEN** `download.targets` declares `boot` and `app`, each with its own channel and command
- **THEN** the document validates and the loader reports both targets in declaration order

#### Scenario: A target is complete on its own

- **WHEN** a target declares `channel` `serial:0` and `command` `["prog"]` while the block declares nothing else
- **THEN** that target carries exactly those values, with no member taken from the block

#### Scenario: The unnamed shape is a target too

- **WHEN** the block declares `channel` and `command` and no `targets`
- **THEN** the loader reports one target whose name is absent, and every later step
  treats it as the selected target

#### Scenario: Unknown member inside a target is ignored

- **WHEN** a target carries a member this version does not implement, such as `erase`
- **THEN** the document still validates and that member has no effect

#### Scenario: A target's channel follows the block's rule

- **WHEN** a target declares `channel` `probe` and no entry of this document declares that alias
- **THEN** the document fails as `config-invalid`, naming the document and `probe`

### Requirement: A malformed targets member is refused

`targets` that is not an array, an empty array, an element that is not an object and
an element missing `name`, `channel` or `command` SHALL each fail as `config-invalid`.
A failure decided by the member or the array SHALL name the document; a failure
decided inside one element SHALL name the document and that target, by its `name`
when it has one and by its index otherwise.

#### Scenario: targets is not an array

- **WHEN** `targets` is a string or an object
- **THEN** the document fails as `config-invalid` naming the document and `targets`

#### Scenario: targets is empty

- **WHEN** `targets` is `[]`
- **THEN** the document fails as `config-invalid` naming the document and `targets`

#### Scenario: A target is not an object

- **WHEN** an element of `targets` is a string, an array or `null`
- **THEN** the document fails as `config-invalid`, naming the document and the
  element's index

#### Scenario: A target omits a required member

- **WHEN** a target omits `name`, `channel` or `command`
- **THEN** the document fails as `config-invalid`, naming the document and that
  target by name or index

### Requirement: A target name identifies one target in a document

A target `name` SHALL be a non-empty string without ASCII whitespace, SHALL be unique
among the block's targets and SHALL be matched exactly and case-sensitively. Any other
spelling, a non-string, and a name another target repeats SHALL fail as
`config-invalid`, naming the document and the name.

#### Scenario: Two targets repeat a name

- **WHEN** two targets are both named `app`
- **THEN** the document fails as `config-invalid`, naming the document and `app`

#### Scenario: A name is malformed

- **WHEN** a target's `name` is `""`, `" "`, `"boot loader"` or a number
- **THEN** the document fails as `config-invalid` naming the document and `name`

#### Scenario: Names are case-sensitive

- **WHEN** one target is `app` and another is `APP`
- **THEN** the document validates, because the two names differ

#### Scenario: A target may spell a channel alias

- **WHEN** a target is named `probe` and a `channels` entry also declares alias `probe`
- **THEN** the document validates, because a target name and a channel alias are
  separate namespaces

### Requirement: The two download shapes are exclusive

A `download` block SHALL declare either the unnamed download's own members
(`channel`, `command`, optional `image`, `pre_download`, `post_download`) or
`targets`, never both. `targets` beside any of those members, and a block that
declares neither shape, SHALL fail as `config-invalid` naming the document. A block
that declares only the unnamed shape SHALL keep validating unchanged.

#### Scenario: targets beside a top-level channel

- **WHEN** the block declares `targets` and a top-level `channel`
- **THEN** the document fails as `config-invalid`, naming the document and both members

#### Scenario: targets beside a top-level command

- **WHEN** the block declares `targets` and a top-level `command`
- **THEN** the document fails as `config-invalid`, naming the document and both members

#### Scenario: targets beside a top-level image

- **WHEN** the block declares `targets` and a top-level `image`
- **THEN** the document fails as `config-invalid`, naming the document and `image`,
  because a target carries its own settings

#### Scenario: targets beside a top-level hook

- **WHEN** the block declares `targets` and a top-level `post_download`
- **THEN** the document fails as `config-invalid`, naming the document and
  `post_download`

#### Scenario: targets alone declare the downloads

- **WHEN** the block declares `targets` and no top-level `channel` or `command`
- **THEN** the document validates and the loader reports no unnamed download

## MODIFIED Requirements

### Requirement: A download selects one declared target

With `--target`, the command SHALL select the declared target whose name matches
exactly, and an unknown spelling SHALL fail as `config-invalid` naming the option and
listing the declared names. Without `--target`, exactly one declared target SHALL be
selected, and several SHALL fail as `config-invalid` listing them. A document that
declares one unnamed download SHALL run it and SHALL refuse `--target`. The selection
SHALL precede the image, the channel and every lease request.

#### Scenario: An explicit target is selected

- **WHEN** the document declares `boot` and `app` and `--target app` is given
- **THEN** the run uses `app`'s channel, command, image and hooks, and reports `app`

#### Scenario: One declared target needs no flag

- **WHEN** the document declares exactly one named target and `--target` is omitted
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

#### Scenario: A target is refused

- **WHEN** the document declares one unnamed download and `--target app` is given
- **THEN** the command fails as `config-invalid` naming `--target`

#### Scenario: Selection precedes the image

- **WHEN** `--target nope` is given and the selected image path does not exist
- **THEN** the command fails naming the target, before the image is inspected or any
  lease is requested

### Requirement: The download image is the command's or the document's

The image SHALL be `<IMAGE>` resolved against the working directory when given, else
the selected target's `image`. When neither is present the command SHALL fail as
`config-invalid` naming the document. The chosen path SHALL be made absolute, and
SHALL exist, be a regular file and be readable; any other answer SHALL fail as
`config-invalid` naming that path.

#### Scenario: The command-line image wins

- **WHEN** `<IMAGE>` is given and the selected target also declares `image`
- **THEN** `<IMAGE>` is used, resolved against the working directory

#### Scenario: The document's image is used

- **WHEN** `<IMAGE>` is omitted and the selected target declares `image`
- **THEN** the loader-resolved path is used

#### Scenario: An unusable image is refused

- **WHEN** no image is declared, or the chosen path is absent, not a regular file or
  unreadable
- **THEN** the command fails as `config-invalid` naming the document or that path,
  before any lease request

### Requirement: The download channel and baud rate are the bench's

The selected target's `channel` SHALL resolve to one canonical channel - its canonical
spelling, or the single alias this document's `channels` declares - and the effective
`baud_rate` SHALL be the DUT file's entry, else the document's entry, else 115200,
exactly as the channel loader merges them. The daemon's channel list SHALL carry that
channel for that DUT, and a list without that row SHALL fail as `channel-not-found`.

#### Scenario: An alias resolves to its canonical channel

- **WHEN** the selected target's `channel` is an alias one channel entry declares
- **THEN** the lease names that entry's canonical channel

#### Scenario: The DUT overrides the document's baud rate

- **WHEN** the DUT file's entry and the document's entry both declare `baud_rate`
- **THEN** the DUT file's value becomes `{baud_rate}`

#### Scenario: The bench does not carry the channel

- **WHEN** the channel list has no row for that DUT and channel
- **THEN** the command fails as `channel-not-found` and sends no `channel.lend`

### Requirement: A download holds one lease across its hooks and its programmer

The command SHALL lend one channel with holder `download` and the selected `hw_id`,
render `{port}` from the lease's port and `{baud_rate}` and `{image}` from the settled
values, and use every argument verbatim with no shell and no splitting. It SHALL call
`pre_download` before the child and `post_download` after it, in that order. A hook
SHALL run on the board the lease named, its output SHALL be discarded, and its failure
SHALL stop the download before the child or end it after.

#### Scenario: The whole sequence runs in order

- **WHEN** the selected target declares both hooks and the programmer exits `0`
- **THEN** the daemon receives `channel.lend`, `device.run` for the pre-hook, then the
  child runs, then `device.run` for the post-hook, then `channel.release`

#### Scenario: A failed pre-hook stops the child

- **WHEN** `device.run` for the pre-hook fails
- **THEN** the programmer does not run and that failure's kind is reported

#### Scenario: A failed child skips the post-hook

- **WHEN** the programmer exits non-zero
- **THEN** no post-hook call is made

### Requirement: A declared hook runs whether or not the script defines it

A selected target that declares `pre_download` or `post_download` SHALL have that
name called on the board the lease named, whatever the script contains; a script that
lacks it makes the call fail, and that failure is reported.

#### Scenario: A declared hook always runs

- **WHEN** the selected target declares `post_download` and the script does not define it
- **THEN** the call is made and its failure is reported

### Requirement: An undeclared hook follows the script's convention

An undeclared hook SHALL be called only when the script contains a line beginning at
column zero with `def pre_download(` or `def post_download(`. It SHALL then be called
by that name, and skipped otherwise, reported as `null` in JSON and `-` in text.

#### Scenario: The convention finds the function

- **WHEN** the selected target omits `pre_download` and the script defines a top-level
  `def pre_download(`
- **THEN** `pre_download` is called and reported

#### Scenario: The convention skips an absent function

- **WHEN** the selected target omits `pre_download` and the script defines no top-level
  `def pre_download(`
- **THEN** no pre-hook call is made and `null` is reported

#### Scenario: An indented definition is not top-level

- **WHEN** the only `def pre_download(` in the script is indented
- **THEN** no pre-hook call is made

### Requirement: A download reports eleven fixed members

`--json` SHALL print exactly one object whose members are, in order: the strings
`dut` and `hw_id`; `target` as the selected name or `null`; the strings `channel`,
`port` and `image`; the hook members `pre_download` and `post_download` (`string` or
`null`); the integer `exit_code` `0`; and the captured `stdout` and `stderr`, each
decoded as UTF-8 with invalid sequences replaced. The default SHALL print those facts
as `name: value` lines with `-` for a skipped hook or an unnamed target and without
the captured bodies. Nothing SHALL be printed before the last step succeeded.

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

#### Scenario: An unnamed download reports no target

- **WHEN** the document declares one unnamed download and the run succeeds
- **THEN** the object carries `"target": null` and the text carries `target: -`


#### Scenario: A failure prints no partial object

- **WHEN** any step fails after the image was settled
- **THEN** stdout stays empty

### Requirement: The download channel names a canonical channel or an alias this document declares

In the unnamed shape, `download.channel` SHALL be a required string naming `serial:0` through `serial:3` or an alias
exactly one entry of this document's own `channels` declares - never a DUT file's - and that alias
SHALL be one the channel loader accepts. A target's `channel` SHALL follow the same rule. Any other string, an alias more than one entry declares and
an alias the loader refuses SHALL fail as `config-invalid` naming the document and the name.

#### Scenario: The channel is canonical

- **WHEN** `download.channel` is `serial:2`
- **THEN** the document validates whether or not its `channels` array declares serial:2

#### Scenario: The channel is an alias this document declares

- **WHEN** a `channels` entry declares `alias` `probe` and `download.channel` is `probe`
- **THEN** the document validates and that entry's channel is the one the block names

#### Scenario: The name is neither

- **WHEN** `download.channel` is `probe` and no entry of this document declares that alias
- **THEN** the document fails as `config-invalid`, naming the document and `probe`

#### Scenario: The channel is not a usable alias

- **WHEN** `download.channel` is `""`, `" "` or `serial:7`, and an entry declares that alias
- **THEN** the document fails as `config-invalid` naming the document, because the channel loader
  refuses that alias

#### Scenario: Two entries declare the same alias

- **WHEN** two `channels` entries declare `alias` `probe` and `download.channel` is `probe`
- **THEN** the document fails as `config-invalid`, naming the document and the repeated alias

#### Scenario: A bench renames the alias

- **WHEN** a DUT file's entry overrides the alias of the channel whose entries declare `probe`
- **THEN** `download.channel` `probe` still validates and still names that channel

### Requirement: The download command is an argv template

In the unnamed shape, `download.command` SHALL be required and SHALL be a non-empty array of strings used verbatim as
argv. Its first element SHALL be neither empty nor all ASCII whitespace; a later element MAY be
empty.
Each element MAY carry `{port}`, `{baud_rate}` and `{image}`, repeated or in any element. A target's `command` SHALL follow the same rule. An
unpaired `{` or `}`, or a placeholder naming anything else, SHALL fail as `config-invalid` naming
the document.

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

In the unnamed shape, `download.image` SHALL be optional. When declared it SHALL be a non-empty string, not all ASCII
whitespace and not an absolute path, and it SHALL resolve against the directory holding
`plugin.json`, exactly as `script` does; leaving that directory SHALL NOT be refused. The loader,
`hand plugin check` and `hand device setup` SHALL NOT require the file to exist, because the
firmware may not be built yet or a later download may name another image. A target's `image` SHALL follow the same rule. An image SHALL never be a package section.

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

In the unnamed shape, `download.pre_download` and `download.post_download` SHALL be optional. When declared, each SHALL
match `[A-Za-z_][A-Za-z0-9_]*`; any other string SHALL fail as `config-invalid` naming the document
and the member. The loader SHALL NOT resolve either name in the script: a hook the script does not
define belongs to the command that runs it, not to the document. An omitted hook SHALL take no
value.

#### Scenario: Both hooks are identifiers

- **WHEN** `pre_download` is `prepare` and `post_download` is `_verify2`
- **THEN** the document validates and the loader reports both names

#### Scenario: A hook is not an identifier

- **WHEN** `pre_download` is `2prepare`, `pre download` or empty
- **THEN** the document fails as `config-invalid`, naming the document and `pre_download`

#### Scenario: A hook the script does not define

- **WHEN** `post_download` names a function the script does not define
- **THEN** the document still validates, because resolving a hook belongs to a download
