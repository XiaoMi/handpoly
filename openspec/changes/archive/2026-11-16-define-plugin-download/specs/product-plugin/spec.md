# Delta — product-plugin

## ADDED Requirements

### Requirement: The download block is one optional object

A plugin document MAY carry a top-level `download` object: the settings a later download command
reads to build the line it runs. Omitting it SHALL leave the document with no download block. A
`download` member that is present but is not a JSON object SHALL fail as `config-invalid`, naming
the document. A member inside the block that this version does not implement SHALL be ignored, and
a name repeated inside the block SHALL already fail under the document's one-object rule.

#### Scenario: A document declares no download block

- **WHEN** a plugin document omits `download`
- **THEN** it validates and the loader reports no download block

#### Scenario: The download member is not an object

- **WHEN** `download` is a string, an array, a number or `null`
- **THEN** the document fails as `config-invalid` naming the document

#### Scenario: Unknown member inside the block is ignored

- **WHEN** the `download` block carries a member this version does not implement, such as `transport`
- **THEN** the document still validates and that member has no effect

#### Scenario: Repeated member inside the block

- **WHEN** the `download` block declares `channel` twice
- **THEN** the document fails as `config-invalid`, naming the document and `channel`

### Requirement: The download channel names a canonical channel or an alias this document declares

`download.channel` SHALL be a required string naming `serial:0` through `serial:3` or an alias
exactly one entry of this document's own `channels` declares - never a DUT file's - and that alias
SHALL be one the channel loader accepts. Any other string, an alias more than one entry declares and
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

`download.command` SHALL be required and SHALL be a non-empty array of strings used verbatim as
argv. Its first element SHALL be neither empty nor all ASCII whitespace; a later element MAY be
empty.
Each element MAY carry `{port}`, `{baud_rate}` and `{image}`, repeated or in any element. An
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

`download.image` SHALL be optional. When declared it SHALL be a non-empty string, not all ASCII
whitespace and not an absolute path, and it SHALL resolve against the directory holding
`plugin.json`, exactly as `script` does; leaving that directory SHALL NOT be refused. The loader,
`hand plugin check` and `hand device setup` SHALL NOT require the file to exist, because the
firmware may not be built yet or a later download may name another image. An image SHALL never be a
package section.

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

`download.pre_download` and `download.post_download` SHALL be optional. When declared, each SHALL
match `[A-Za-z_][A-Za-z0-9_]*`; any other string SHALL fail as `config-invalid` naming the document
and the member. The loader SHALL NOT resolve either name in the script: a hook the script does not
define belongs to the command that runs it, not to the document. An omitted hook SHALL take no
value, and no behaviour SHALL depend on either name in this change.

#### Scenario: Both hooks are identifiers

- **WHEN** `pre_download` is `prepare` and `post_download` is `_verify2`
- **THEN** the document validates and the loader reports both names

#### Scenario: A hook is not an identifier

- **WHEN** `pre_download` is `2prepare`, `pre download` or empty
- **THEN** the document fails as `config-invalid`, naming the document and `pre_download`

#### Scenario: A hook the script does not define

- **WHEN** `post_download` names a function the script does not define
- **THEN** the document still validates, because resolving a hook belongs to a download

## RENAMED Requirements

- FROM: `### Requirement: The script is one file that travels`
- TO: `### Requirement: The script is one script file that travels`

## MODIFIED Requirements

### Requirement: The script is one script file that travels

`script` SHALL carry the relative path of the one script file that travels to a board as a package
section, and that path SHALL name an existing, readable regular file whose bytes are UTF-8 text. An
image a `download` block names SHALL NOT be a package section: a package carries the manifest and
the script.

#### Scenario: Script is absent

- **WHEN** `script` names a file that does not exist
- **THEN** the document fails as `config-invalid` naming both the plugin document and the missing script

#### Scenario: Script is a directory

- **WHEN** `script` names a directory rather than a regular file
- **THEN** the document fails as `config-invalid` naming both the plugin document and that path
