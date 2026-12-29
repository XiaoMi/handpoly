# product-plugin Specification

## Purpose

Describes the per-product document that declares a product's model, the script a board runs and the channel defaults its benches share, and the rules that let a host resolve that document before anything is pushed to a board.

## Requirements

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

### Requirement: `version` is reported, not interpreted

`version` MAY carry a non-empty string; it names something a person reads - the product
revision - and no behaviour SHALL depend on it.

#### Scenario: Version is carried but not interpreted

- **WHEN** a plugin document declares `version` `0.1.0`
- **THEN** it validates, and no behaviour depends on the value beyond reporting it

#### Scenario: Unknown member is ignored

- **WHEN** a plugin document carries a member the loader does not implement, such as `targets`
- **THEN** the document still validates and that member has no effect

### Requirement: `model` is the pairing key

`model` SHALL carry a non-empty string without ASCII whitespace; it names the product family and is
the key that pairs a local `.hand/plugin.json` with a board: a local document whose `model` equals the
published package's `model` is that board's document, and one whose `model` differs is refused. No
other behaviour depends on either value.

#### Scenario: Model is carried but not interpreted

- **WHEN** a plugin document declares `model` `lock`
- **THEN** it validates, and beyond pairing a local document with its board no behaviour depends
  on the value

#### Scenario: Model pairs a local document with its board

- **WHEN** the working directory's `.hand/plugin.json` declares `model` `stm32h743` and the
  attached board's package carries `model` `stm32h743`
- **THEN** the local document is used for that board

#### Scenario: Model is malformed

- **WHEN** `model` is absent, empty, or contains ASCII whitespace
- **THEN** the document fails as `config-invalid` naming the file

### Requirement: `channels` carries channel entries

`channels` MAY carry an array of the channel entries `channel-management` defines; it SHALL
carry at most one entry per channel locator, spelled as `control-link` defines. An entry's
`alias` SHALL be usable - non-empty, without ASCII whitespace, not of the form
`word:<digits>` - and unique within the document. The loader SHALL judge both rules when it
loads the document; a breach SHALL fail as `config-invalid` naming the document, the alias
and its channel or channels.

#### Scenario: Unknown member inside a channel entry is ignored

- **WHEN** a `channels` entry carries a member the loader does not implement, such as `rts`
- **THEN** the document still validates and that member has no effect

#### Scenario: Two entries declare the same alias

- **WHEN** two `channels` entries, for `serial:0` and `serial:1`, both declare alias `burn`
- **THEN** the document fails to load as `config-invalid` naming the document, `burn` and both channels

#### Scenario: An alias is not usable

- **WHEN** an entry declares an alias that is empty, holds ASCII whitespace, or is of the form `word:<digits>`, such as `serial:1` or `swd:01`
- **THEN** the document fails to load as `config-invalid` naming the document, the alias and its channel

#### Scenario: The check refuses the broken document

- **WHEN** `hand plugin check` runs on a document that repeats an alias or declares an unusable one
- **THEN** it exits non-zero, names the file, the alias and the channel or channels on stderr, prints nothing on stdout and writes nothing

#### Scenario: Setup refuses the broken document before publishing

- **WHEN** `hand device setup --from` names a document that repeats an alias or declares an unusable one
- **THEN** the setup fails as `config-invalid` naming the file before any daemon is asked, nothing is published, and the device keeps its previously published package

#### Scenario: A published package carrying such a manifest is invalid

- **WHEN** a board's published package carries a manifest that repeats an alias or declares an unusable one
- **THEN** the package fails validation naming `/product/plugin.pkg`, the board binds with the built-in defaults, `channel ls`, `read`, `attach` and `send` answer with those defaults and no warning, and `hand call`, `hand download` and a lease fail as `config-invalid` naming the package path

### Requirement: Plugin references resolve against the document

Schema path members a plugin document declares, such as `script` and `image`, SHALL
resolve relative to the directory holding `plugin.json`, never relative to the working
directory or to the DUT file that references the plugin. A `script` MAY resolve outside
that directory, so products may share one script: living elsewhere SHALL NOT be refused,
and a reader MAY report it. Embedded command elements SHALL instead follow this
capability's executable-resolution and argv-template rules.

#### Scenario: Resolution ignores the working directory

- **WHEN** a command runs from an unrelated directory and loads a plugin whose `script` is `actions.py`
- **THEN** the sibling `actions.py` is found and the document validates

#### Scenario: A shared script outside the plugin directory

- **WHEN** `plugin.json` declares `script` `../shared/actions.py`, which exists and reads as text
- **THEN** the document validates and that file is the script the package carries

#### Scenario: A resource argument is not a document reference

- **WHEN** the selected command carries `{tool_dir}/targets/chip.yaml` and the document is outside the selected tool's directory
- **THEN** the argument uses the selected tool-directory value, without being rebased to the document or DUT directory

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

### Requirement: The script is self-contained

The `script` member SHALL name a file that imports nothing provided by another file in its own directory, because that one file is what later travels to a board and a sibling import would resolve on the host while failing there. A script importing a module the host resolves outside its directory SHALL validate.

#### Scenario: Sibling module is imported

- **WHEN** `actions.py` contains `from helpers import reset` and `helpers.py` sits beside it
- **THEN** the document fails as `config-invalid`, naming the import

#### Scenario: Standard library import

- **WHEN** `actions.py` imports `time` and `machine`
- **THEN** the document validates

### Requirement: A plugin failure degrades at load and fails at install

Ordinary channel commands SHALL use cached package entries, or built-in defaults for an
absent/invalid package, and SHALL emit no configuration warning. A request requiring a
product document SHALL reject an existing malformed local document rather than falling
back. An absent local document SHALL use a valid cached package. Setup SHALL reject an
unreadable or invalid source document before publishing.

#### Scenario: Plugin disappears after a valid install

- **WHEN** the request-local document is deleted after a package was published
- **THEN** ordinary channel commands keep the cached package's settings without warnings,
  and document-dependent requests fall back to that valid package

#### Scenario: Install refuses a broken plugin

- **WHEN** setup is given a source document that is missing or malformed
- **THEN** it fails as `config-invalid` before publishing and writes no binding file

#### Scenario: Warning is not repeated

- **WHEN** repeated requests meet an invalid package or malformed local document
- **THEN** ordinary channel commands emit no warning; each document-dependent request reports its own failure

#### Scenario: A download refuses a broken plugin

- **WHEN** the requesting cwd holds a malformed `.hand/plugin.json`
- **THEN** download fails as `config-invalid` naming that path inside lend, acquires no lease and prints no success output

### Requirement: Product plugin package

A package SHALL be one file, with every integer little-endian: an `HPKG` header, a
contiguous table of 12-byte entries with no bytes between entries, then the
sections. Each entry SHALL be `type`, `offset` and `length` as `u32`.

#### Scenario: The entry table is contiguous

- **WHEN** a package is built
- **THEN** its entries form one contiguous table of 12-byte entries with no bytes between them, and each entry is `type`, `offset` and `length` as `u32`

### Requirement: The sections a package carries

A package SHALL carry exactly one manifest (type `1`, the exact `plugin.json` bytes), one
script (type `2`, the exact script bytes) and one channel section (type `3`, the
channel declarations the document's `carriers` state, in the encoding below). Type
`0` is reserved and a type above `3` SHALL be ignored. Otherwise the file is not a
version 1 package.

#### Scenario: A package carries the document and script

- **WHEN** a package is built from a validated plugin document and its script
- **THEN** the table has one manifest entry, one script entry and one channel entry whose lengths equal the section bytes

#### Scenario: The channel section is present without carriers

- **WHEN** a package is built from a document that declares no `carriers`
- **THEN** the channel section is present and carries an empty declaration array

#### Scenario: Unknown section type is ignored

- **WHEN** a version 1 package carries an entry of type `4` beside the manifest, script and channel entries
- **THEN** the package remains valid, and the three entries keep their offsets and lengths

#### Scenario: A required section is missing

- **WHEN** a version 1 package has no manifest entry, no script entry or no channel entry
- **THEN** the file is not a version 1 package

#### Scenario: Reserved type is refused

- **WHEN** an entry declares type `0`
- **THEN** the file is not a version 1 package

### Requirement: Package header

The header SHALL be 16 bytes, in this order: magic `HPKG` (4), version `1` (`u16`),
`header_len` (`u16`), `total_len` (`u32`), `entry_count` (`u16`), `entry_size` `12`
(`u16`). `header_len` SHALL equal `16 + entry_count * 12`; `total_len` SHALL equal
the file length and the last section SHALL end at `total_len`.

#### Scenario: The header is fixed width

- **WHEN** a package is built
- **THEN** bytes `0..4` are `HPKG`, `4..6` the version `1`, `8..12` the file length and `14..16` the entry size `12`

#### Scenario: The table starts at header_len

- **WHEN** a package carries two entries
- **THEN** `header_len` is `40`, the first entry sits at byte `16`, and the first section starts at byte `40`

#### Scenario: Wrong magic is refused

- **WHEN** the first four bytes are not `HPKG`
- **THEN** the file is not a version 1 package

### Requirement: Package padding and bounds

Section offsets SHALL be 4-byte aligned, strictly ascending by type, non-overlapping
and at or after `header_len`; every byte between two sections SHALL be `0`. A file that breaks any of these rules is not a version 1 package.

#### Scenario: Sections are separated by zero bytes

- **WHEN** a section ends before the next 4-byte boundary
- **THEN** the bytes up to that boundary are `0` and the next entry's offset names that boundary

#### Scenario: Non-zero padding is refused

- **WHEN** a byte between two sections is not `0`
- **THEN** the file is not a version 1 package

#### Scenario: Overlapping or reordered sections are refused

- **WHEN** two sections overlap, an offset is below `header_len`, or entries are not strictly ascending by type
- **THEN** the file is not a version 1 package

### Requirement: Canonical package vector

`openspec/fixtures/plugin-package/plugin.pkg` SHALL NOT be committed. The canonical version 1 package SHALL be generated from the pinned manifest, channel and script bytes by `scripts/generate-plugin-package-fixtures.py`, which SHALL pin the header, the three entries and every zero padding byte. The text sources under `openspec/fixtures/plugin-package/tree/` SHALL remain as the readable fixture sources.

#### Scenario: No binary package is committed

- **WHEN** the fixture source directory is listed from the tracked tree
- **THEN** it holds the README and the `tree/` sources, and neither the generator nor `plugin.pkg`

#### Scenario: Check reproduces the package

- **WHEN** the plugin-package generator's `--check <dir>` runs against a directory generated from the pinned bytes
- **THEN** it reports no mismatch and that directory's package equals the generated bytes

#### Scenario: The vector pins padding

- **WHEN** the canonical package is read at the pinned offsets
- **THEN** every gap between sections is `0`

#### Scenario: The vector pins the channel section

- **WHEN** the canonical package's channel section is decoded
- **THEN** it equals the declarations the pinned manifest's `carriers` state, in the encoding the channel section requirement defines

#### Scenario: The tree holds the pinned text

- **WHEN** the `tree/plugin.json` and `tree/actions.py` bytes are compared with the pinned manifest and script
- **THEN** those readable fixture sources match the generator's pinned values byte for byte

### Requirement: The document is one UTF-8 JSON object

The document SHALL be UTF-8 text holding exactly one JSON object: no byte-order
mark, and nothing after that object except JSON whitespace. The same member name
SHALL NOT appear twice in one JSON object, at the document's own level or inside
any object nested in it, including a channel entry. A document that repeats a
name SHALL fail as `config-invalid`, naming the file and the repeated name, so a
value an author believed they had written is never silently replaced.

#### Scenario: Repeated member at the document's level

- **WHEN** a document declares `model` twice in one object
- **THEN** it fails as `config-invalid`, naming the file and `model`

#### Scenario: Repeated member inside a channel entry

- **WHEN** one `channels` entry declares `baud_rate` twice
- **THEN** the document fails as `config-invalid`, naming the file and `baud_rate`

#### Scenario: Bytes follow the object

- **WHEN** a document holds one JSON object followed by a second value
- **THEN** it fails as `config-invalid` naming the file

#### Scenario: Byte-order mark

- **WHEN** the document begins with a UTF-8 byte-order mark
- **THEN** it fails as `config-invalid` naming the file

#### Scenario: Not UTF-8

- **WHEN** the document's bytes are not valid UTF-8
- **THEN** it fails as `config-invalid` naming the file

### Requirement: The check reports the package a document would build

`hand plugin check <plugin.json> [--json]` SHALL validate one plugin document by
the rules the loader and the package builder apply, and SHALL report the package
that document would produce. It SHALL write no file, open no port, start no
daemon and require no board. A document that fails SHALL fail as `config-invalid`
naming the file, print nothing on stdout, and exit non-zero per `cli-conventions`.

#### Scenario: A document reports its package

- **WHEN** `hand plugin check` runs on the fixture document that produces the canonical package
- **THEN** it exits 0 and reports `total_bytes` 239 with a `manifest` section at offset 40 and a `script` section after it

#### Scenario: A broken document prints no payload

- **WHEN** `hand plugin check` runs on a document that repeats `model`
- **THEN** it exits non-zero, names the file and `model` on stderr, and prints nothing on stdout

#### Scenario: The check has no side effects

- **WHEN** `hand plugin check` runs with no board attached and no daemon running
- **THEN** it answers from the files alone and writes nothing

### Requirement: The check's object members are fixed

With `--json` the check SHALL print exactly one object with `document` (absolute
path), `model`, `version` (the string or `null`), `script` (`path`, integer
`bytes`, boolean `outside`), `channels` (the declared entries in document order),
`carriers` (the declared entries in document order) and `package` (integer
`total_bytes` and `sections`, each carrying `type`, `name` of `manifest`, `script`
or `channels`, `offset` and `length`).

#### Scenario: A shared script is reported, not refused

- **WHEN** the document's `script` lies outside the document's directory
- **THEN** the check succeeds and `script.outside` is `true`

#### Scenario: Declared channels are reported

- **WHEN** a document declares one `serial:0` entry with a baud rate and an alias
- **THEN** `channels` holds that one entry, carrying that baud rate and alias

#### Scenario: Declared carriers are reported

- **WHEN** a document declares one `attached`-device carrier and one `board`-device carrier
- **THEN** `carriers` holds both entries in document order, each with its `channel`, `device` and the members its device kind defines

#### Scenario: The channel section is reported

- **WHEN** the check reports the package of a document with carriers
- **THEN** `package.sections` carries a section of `type` `3` named `channels` with its offset and length

### Requirement: The check's text mode mirrors the JSON

The default mode SHALL print the same facts as readable text.

#### Scenario: The text report carries the same facts

- **WHEN** the check runs without `--json` on a document it validates
- **THEN** its readable text reports the same facts the JSON object carries

### Requirement: A carrier member names no endpoint, stream or control link

No member of a carrier SHALL name an endpoint, a stream or the control link.

#### Scenario: Carriers stay free of internal terms

- **WHEN** the check reports a document's `carriers`
- **THEN** no member of a carrier names an endpoint, a stream or the control link

### Requirement: `plugin info` reports the published package

`hand plugin info --device <HW_ID> [--json]` SHALL read `/product/plugin.pkg` from
one board through the daemon's control session for that board, validate the bytes
as a version 1 package by the format rules this capability states, and report the
package layout. It SHALL start a daemon when none answers, open no control port
itself, and set no deadline of its own.

#### Scenario: The published package is reported

- **WHEN** `plugin info` runs for a board whose `/product/plugin.pkg` is the canonical package
- **THEN** it exits 0 and reports `total_bytes` 239 with a `manifest` section at offset 40 and a `script` section after it

#### Scenario: The read goes through the held session

- **WHEN** `plugin info` runs while a daemon holds the board's control port
- **THEN** the bytes arrive as `fs.get` blocks read on that session, the command opens no port, and no second daemon is started

#### Scenario: An unknown type is reported, not refused

- **WHEN** the stored package carries an entry of type `3` beside the manifest and script
- **THEN** the command exits 0 and reports that section with its `type`, `offset` and `length` and no `name`

### Requirement: `plugin info` reads and interprets nothing

The command SHALL write nothing to the board: it makes no `fs.put` and no
`fs.remove`. It SHALL interpret nothing either: the script section is reported as
a section, never executed or parsed, and no document, model, version or channel
is derived from the manifest.

#### Scenario: The board keeps its file

- **WHEN** `plugin info` succeeds
- **THEN** the stored bytes are unchanged, because no `fs.put` and no `fs.remove` was sent

#### Scenario: The script is not executed

- **WHEN** the stored script section holds Python source
- **THEN** the command reports the section's offset and length and runs nothing

### Requirement: `plugin info` failures keep their meaning

A failure SHALL print nothing on stdout and exit non-zero per `cli-conventions`.
`--device` naming no enumerated board SHALL be `channel-not-found`. A control port
that cannot be opened, and an exchange that fails without a board answer, SHALL be
`channel-offline`. A path the link refuses SHALL be `invalid-request`, and a daemon
older than `device.read` SHALL be `ipc-unavailable` naming the method.

#### Scenario: The board cannot be reached

- **WHEN** the selected board's control port cannot be opened
- **THEN** the command fails as `channel-offline` naming the board and the reason, because the port it needs is the board's control port, not a product channel

#### Scenario: The selector names no board

- **WHEN** `--device` names a hardware ID that does not enumerate
- **THEN** the command fails as `channel-not-found` and prints nothing on stdout

#### Scenario: An older daemon is named

- **WHEN** the daemon does not implement `device.read`
- **THEN** the command fails as `ipc-unavailable`, names the method, and prints nothing on stdout

### Requirement: `config-invalid` names what the package lacks

A path that stores no file, which the board answers as `path-unknown`, and bytes
that break any rule of the package format SHALL both fail the command as
`config-invalid` naming the path and the reason - the absence, or the first rule
that broke. Neither SHALL be reported as a layout, and stdout SHALL stay empty.
The absence SHALL also carry a hint naming `hand device setup` as the command that
publishes the file.

#### Scenario: Nothing is published

- **WHEN** the board stores no `/product/plugin.pkg` and answers `path-unknown`
- **THEN** the command fails as `config-invalid`, names that path, hints that `hand device setup --from <FILE> --device <hw_id>` publishes it, prints nothing on stdout, and exits non-zero

#### Scenario: Truncated file is refused

- **WHEN** the stored file is shorter than the length its header declares
- **THEN** the command fails as `config-invalid`, reports no layout, and prints nothing on stdout

#### Scenario: Refusal names the rule

- **WHEN** any format rule fails
- **THEN** stderr names `/product/plugin.pkg` and the rule, and stdout stays empty

### Requirement: Any other board answer is `channel-offline`

A board answer of any kind other than `path-unknown` - `unsupported-method`,
`invalid-params`, `malformed-frame`, `store-full` - SHALL fail the command as
`channel-offline`, carrying the board's own text and naming the board. It SHALL NOT
be reported as `config-invalid` and SHALL NOT produce a layout.

#### Scenario: A board refusal is not a package fault

- **WHEN** the board answers the read with `malformed-frame`
- **THEN** the command fails as `channel-offline` naming the board and the board's text, and stdout stays empty

### Requirement: Every header rule decides the stored bytes

The reader SHALL refuse a package whose magic is not `HPKG`, whose version is not
1, whose `header_len` is not `16 + entry_count * 12`, whose `entry_size` is not
12, and whose `total_len` is not the file length with the last section ending
there.

#### Scenario: Wrong magic is refused

- **WHEN** the first four bytes are not `HPKG`
- **THEN** the command fails as `config-invalid` naming the magic, and no layout is reported

#### Scenario: Wrong version is refused

- **WHEN** the header's version is not 1
- **THEN** the command fails as `config-invalid` naming the version, and no layout is reported

#### Scenario: A header that disagrees with the file is refused

- **WHEN** `total_len` is not the file length, or the last section ends before it
- **THEN** the command fails as `config-invalid` naming that arithmetic

### Requirement: Every table rule decides the stored bytes

The reader SHALL refuse a package that carries reserved type `0`, that misses or
repeats a manifest or script entry, whose entries are not strictly ascending by
type, and whose sections are misaligned, overlapping, below `header_len`, out of
bounds or separated by a non-zero byte.

#### Scenario: A missing script section is refused

- **WHEN** the stored file carries a manifest entry but no script entry
- **THEN** the command fails as `config-invalid` naming that rule

#### Scenario: Non-zero padding is refused

- **WHEN** a byte between two sections is not `0`
- **THEN** the command fails as `config-invalid` naming the padding

### Requirement: `plugin info` reports the same package object as the check

With `--json` the command SHALL print exactly one object with `hw_id`, `path` and
`package`; `package` SHALL carry integer `total_bytes` and `sections`, each
carrying `type`, `name` of `manifest` or `script` when the type names one, `offset`
and `length`. It SHALL carry no `size`, no `dut` and no document member.

#### Scenario: The board and the check agree

- **WHEN** the stored package equals the package `hand plugin check` builds from a document and both run with `--json`
- **THEN** the two `package` objects are equal, because both are rendered from the same layout type by the same code

#### Scenario: Text mode prints the same facts

- **WHEN** the command runs without `--json`
- **THEN** stdout carries the hardware ID, the path, `total_bytes` and each section's type, name, offset and length as readable text, not JSON

### Requirement: hand call calls one function a board's script defines

`hand call <FUNCTION> [ARGS]... [--device <DEVICE>] [--json]` SHALL call the selected board's resolved
script through the daemon's MicroPython REPL session, starting a daemon when needed.
`DEVICE` SHALL select an enumerated 16-digit `hw_id`, never a model or host alias; without
it the bench's only board SHALL be selected.

#### Scenario: A run reaches the board through the daemon

- **WHEN** `hand call step --device 05B8FFD649769855` runs while no daemon answers
- **THEN** it starts a daemon, sends one `device.run` with the requesting cwd and no `args` member, and opens no CLI serial port

### Requirement: hand call travels only through device.run

The CLI SHALL carry its absolute `cwd` and any parsed positional `args` in `device.run`, open no serial
port, impose no deadline of its own and add no board method or error kind.

#### Scenario: Positional arguments travel in device.run

- **WHEN** `hand call set_relay 1 true --device 05B8FFD649769855` runs
- **THEN** it sends one `device.run` carrying `args: [1, true]` in positional order and reports the eight-member call result with `function: "set_relay"`

#### Scenario: A bad spelling fails before any endpoint

- **WHEN** `--device` is an empty string
- **THEN** the argument parser rejects it before daemon startup or a port is opened

### Requirement: The local script is the one the board's configuration names

The local document SHALL be `.hand/plugin.json` under the working directory the requesting
command carried, and its `script` SHALL resolve against the document's directory, as the
document rules already state. It SHALL be used only when its `model` equals the board's
published package's `model`.

#### Scenario: The local document decides

- **WHEN** `.hand/plugin.json` matches the board's package by `model` and its script prints
  `local`, while the package holds a different script
- **THEN** the call reports `source: local` and prints `local`

#### Scenario: A file that claims no board does not decide

- **WHEN** another directory on the host holds a `.hand/plugin.json` for the board's model
- **THEN** it is invisible to a request from a directory holding none, and the call reports `source: board`

#### Scenario: The configuration directory resolves on Windows

- **WHEN** the call runs on Windows
- **THEN** the local document is `.hand\plugin.json` under the requesting command's working directory,
  verbatim prefix and all, and a directory holding none falls back to the board's package

### Requirement: A local configuration the daemon cannot read fails the call

A `.hand/plugin.json` that exists but does not parse, or that fails any document rule,
SHALL fail the call as `config-invalid` naming it. A `.hand/plugin.json` that is absent
SHALL fail nothing: the board's package is used.

#### Scenario: A file nobody can use

- **WHEN** `.hand/plugin.json` does not parse
- **THEN** the command fails as `config-invalid` naming that file, and nothing runs

#### Scenario: Two files claim one board

- **WHEN** two directories each hold a `.hand/plugin.json` with the board's `model`
- **THEN** each request sees only its own directory's document, so the two never conflict; a
  call from either reports `source: local` with its own path

### Requirement: Only an absence falls back to the board copy

The published copy SHALL be used only when no `.hand/plugin.json` exists under the
requesting command's working directory and the cached package is valid. A
`.hand/plugin.json` that exists but mismatches by `model` or fails a document rule SHALL
fail the command as `config-invalid` naming it, and SHALL NOT fall back.

#### Scenario: No configuration at all

- **WHEN** the working directory holds no `.hand/plugin.json`
- **THEN** the script comes from the board's published package and the report says
  `source: board`

#### Scenario: A broken document is not replaced by an older copy

- **WHEN** `.hand/plugin.json` exists but fails a document rule, and the board holds a script
- **THEN** the command fails as `config-invalid` naming the document, and nothing runs

### Requirement: The board copy is a section of the published package

When board fallback is used, the script SHALL be the script section of the valid package
cached from `/product/plugin.pkg`, located with the structural package reader. A call
SHALL perform no package control read of its own. An absent/invalid package or one with no
script section SHALL fail as `config-invalid` naming the package and hinting `hand device setup`.
The channel section of that package is the firmware's to read at boot; the daemon
SHALL NOT send carriers to the board.

#### Scenario: The section is executed, not the whole file

- **WHEN** the cached package's script section is at offset 152 with length 87 and no matching digest is held
- **THEN** exactly those 87 bytes are sent to the REPL, never the manifest or whole package

#### Scenario: Nothing is published

- **WHEN** the board publishes no package and the local document is absent
- **THEN** the call fails as `config-invalid` naming `/product/plugin.pkg` and hinting setup

#### Scenario: The script comes from the package

- **WHEN** a call falls back to the board copy
- **THEN** the delivered bytes are the package's script section, never a host file

### Requirement: The raw REPL delivers the script when it is due

The daemon SHALL enter the board's raw REPL once per call. When a delivery is due it SHALL first send
one empty `Ctrl-D` and wait for the raw prompt the reset prints, then send the script and `Ctrl-D`.

#### Scenario: The board is not reset

- **WHEN** a call delivers no script because the held digest matches its bytes
- **THEN** no empty `Ctrl-D` is sent, so objects the board held before the call are still there

#### Scenario: The reset precedes the script

- **WHEN** a call delivers a script
- **THEN** the bytes written are `Ctrl-A`, the empty `Ctrl-D` the reset needs, the script's bytes and `Ctrl-D`, the call expression and `Ctrl-D`, in that order

### Requirement: The raw REPL sends the call and splits each reply

The daemon SHALL then send `<FUNCTION>(<ARGS>)` (or `<FUNCTION>()` when no arguments are given) and split each reply `OK<stdout>\x04<stderr>\x04` at its delimiters,
so what printed and what raised stay apart and attributed to the delivery or the call. It SHALL leave
the REPL at its friendly prompt afterwards.

#### Scenario: stdout and stderr stay apart

- **WHEN** a function prints `before` and then raises
- **THEN** `stdout` carries `before` and stderr carries the traceback, and neither contains the other

#### Scenario: The delivery's traceback is the script's

- **WHEN** the script raises while it is being delivered
- **THEN** the failure names the script and never the function, and no `<FUNCTION>()` expression is sent

### Requirement: A call's exchanges share one fixed budget

The delivery's and the call's exchanges SHALL share one 5 s budget, from the script's first byte - or the call's, when no delivery is due - to the last half of the final reply; the
soft reset's handshake SHALL be outside it. On expiry the daemon SHALL interrupt with `Ctrl-C`, drain
within a fixed 1 s grace, and fail the command as `channel-client-too-slow` naming the budget, whatever
the drained reply holds. No flag SHALL change the budget and no client-side deadline SHALL exist.

#### Scenario: A script that never returns

- **WHEN** a function loops forever and is interrupted, so its stderr carries a `KeyboardInterrupt` traceback
- **THEN** the command fails as `channel-client-too-slow`, not as `config-invalid`, and the board's session and REPL state stay held by the daemon

#### Scenario: A delivery that never finishes

- **WHEN** the script loops while it is being delivered, so the call's expression is never sent
- **THEN** the command fails as `channel-client-too-slow` and no digest is recorded for that script

#### Scenario: A client clock does not decide

- **WHEN** a call is queued behind a long provision and then executes within its budget
- **THEN** the command waits for the whole queue and fails only if its exchanges outlive their 5 s

#### Scenario: The handshake does not spend the budget

- **WHEN** the soft reset's prompt arrives after most of its own 1 s bound
- **THEN** the delivery and the call still get their whole 5 s and the call succeeds

### Requirement: Reaching and leaving the raw mode is bounded

Entering the raw mode and leaving it SHALL each be bounded by 1 s, independently of the 5 s budget the
exchanges share; the raw mode SHALL be entered once per call. A raw prompt that does not arrive in
time SHALL fail the command as `channel-offline` and SHALL drop the REPL session state with its
digest, so the next call runs a fresh exchange and delivers the script again.

#### Scenario: A prompt that never arrives

- **WHEN** the exchange runs over the board's `repl:0` stream but no raw prompt arrives within 1 s
- **THEN** the command fails as `channel-offline`, and a later call runs a fresh exchange instead of reusing the dropped state

### Requirement: A raised script or function fails the call

Non-empty stderr SHALL fail the call, when the budget did not expire first: the command SHALL exit
non-zero, SHALL print nothing on stdout, and SHALL report a structured `config-invalid` naming what
raised - the script's path for a failed delivery, the function for a failed call - carrying the
traceback up to the cap and saying when it was cut. An undefined name and a non-callable one are such
failures: their `NameError`/`TypeError` is the traceback. An empty stderr SHALL be the success signal.

#### Scenario: A traceback is reported as a failure

- **WHEN** the function raises `ValueError` and prints nothing before it
- **THEN** the exit status is non-zero, stdout is empty, and stderr carries one structured error naming the function and the traceback

#### Scenario: Printing a traceback-like line is not a failure

- **WHEN** a function prints `Traceback (most recent call last):` and finishes normally
- **THEN** the call succeeds with that line in `stdout` and an empty stderr

#### Scenario: A name the script does not define

- **WHEN** the function named on the command line is not defined by the delivered script
- **THEN** the command fails as `config-invalid` naming that function and carrying the board's `NameError`, and stdout stays empty

#### Scenario: A name bound to nothing callable

- **WHEN** the delivered script binds the called name to a value that is not callable
- **THEN** the command fails as `config-invalid` carrying the board's `TypeError`, and stdout stays empty

### Requirement: The call reports the same facts in both modes

With `--json` the command SHALL print one object with exactly `hw_id`, `function`, `source`,
`document`, `script`, `stdout`, `truncated` and `injected`; in text mode it SHALL print those eight
facts as `name: value` lines, `injected` always as `true` or `false`, with the capture after a
`stdout:` line.

#### Scenario: The JSON object's members are fixed

- **WHEN** a call succeeds with `--json`
- **THEN** stdout parses as one object carrying exactly those eight members, with `source` either `local` or `board` and `injected` a boolean

#### Scenario: Text mode prints the same facts

- **WHEN** the same call is repeated without `--json`
- **THEN** stdout carries the same eight facts as lines, with `injected: false` or `injected: true` printed and `truncated: false` when nothing was cut, and no JSON

### Requirement: Captured output is decoded and bounded

`stdout` SHALL be the call exchange's captured bytes decoded as UTF-8 with invalid sequences
replaced, since a JSON string cannot carry arbitrary bytes; the delivery exchange's output SHALL NOT
be reported. Captured stdout SHALL be capped at 1 MiB and `truncated` SHALL be true only when the cap
cut it. A call that also overran its 5 s budget SHALL fail rather than report a truncated success.

#### Scenario: Binary output is decoded lossily

- **WHEN** a function prints bytes that are not valid UTF-8
- **THEN** the call succeeds and `stdout` carries the UTF-8 reading with the invalid sequences replaced

#### Scenario: A runaway printer is capped

- **WHEN** a function prints more than 1 MiB and finishes inside its budget
- **THEN** the call succeeds with the first 1 MiB in `stdout` and `truncated: true`, and the REPL is still left usable

#### Scenario: The budget outranks the cap

- **WHEN** a function prints more than 1 MiB and is still printing when its budget expires
- **THEN** the call fails as `channel-client-too-slow` and reports no truncated success

#### Scenario: The delivery's output is not reported

- **WHEN** the script prints at delivery time and the function it defines prints nothing
- **THEN** the call succeeds with an empty `stdout` and `injected: true`

### Requirement: The call's fault and daemon failures keep their meaning

A local fault, an absent or invalid package, a raised delivery and a raised call SHALL be
`config-invalid`. A daemon older than `device.run`, or one that refuses `args`
on `device.run` as an unknown parameter, SHALL be `ipc-unavailable`.

#### Scenario: An older daemon

- **WHEN** the running daemon answers `unknown-method` for `device.run`
- **THEN** the command fails as `ipc-unavailable` naming `device.run` and hints at restarting the daemon

#### Scenario: A daemon that predates call arguments

- **WHEN** `hand call` sends non-empty `args` and the running daemon answers `invalid-request`
- **THEN** the command fails as `ipc-unavailable` naming `device.run` and hints at restarting the daemon

### Requirement: FUNCTION is a Python identifier

`<FUNCTION>` SHALL be a Python identifier matching `[A-Za-z_][A-Za-z0-9_]*`, screened by the argument
parser, which SHALL reject every other spelling before a daemon is started or a port is opened. Python
keywords SHALL NOT be screened on the host: a shape-valid keyword reaches the board and fails the call
as `config-invalid` carrying the board's traceback, so no Python-version table is kept here.

#### Scenario: A name that is not an identifier

- **WHEN** `<FUNCTION>` is empty, starts with a digit, or holds a space, a dash or a non-ASCII letter
- **THEN** the argument parser rejects the invocation, and no daemon is started and no port opened

#### Scenario: A keyword reaches the board

- **WHEN** `<FUNCTION>` is `for` and the board rejects the expression it is sent
- **THEN** the command fails as `config-invalid` with the board's `SyntaxError` traceback and an empty stdout

### Requirement: The script is delivered once per board session

The daemon SHALL keep, with the board's REPL session, a digest of the script bytes its last successful
delivery injected. It SHALL deliver the script before calling when no digest is held or the bytes
differ, and SHALL skip the delivery when they agree, so the board's VM state survives between
commands. A warm-up's delivery SHALL be recorded the same way, so a call that follows one skips its
own delivery. No digest SHALL be written to disk and none SHALL be checked against the board.

#### Scenario: The second call keeps the board's state

- **WHEN** a script defines a counter and a function that increments it, and that function is called twice in a row
- **THEN** the answers print `1` and then `2`, the first reports `injected: true` and the second `injected: false`, so the script ran once

#### Scenario: A changed script travels again

- **WHEN** the script's bytes change and the same function is called again
- **THEN** the script is delivered again, `injected: true` is reported, and the function comes from the new bytes

#### Scenario: The board copy and the local file are one script

- **WHEN** the next call's bytes are identical to the delivered ones but come from the board's package
- **THEN** nothing is delivered and the call reports `injected: false`

#### Scenario: A warmed board's first call delivers nothing

- **WHEN** the daemon warmed the board's script before anything called it, and a call follows
- **THEN** the answer reports `injected: false` and runs against the state the warm-up built

### Requirement: A warm-up delivers the cached package's script

The warm-up's script SHALL be the cached package's script section, because a warm-up has no
requesting command to take a working directory from; a request whose local document differs SHALL
deliver that document's script under the delivery rule.

#### Scenario: No script is nothing to warm

- **WHEN** the cached package holds no script section or failed validation
- **THEN** the warm-up ends without a delivery and without a failure

#### Scenario: A mismatching model changes no warm-up

- **WHEN** a board is warmed from its package and a later request comes from a directory whose `.hand/plugin.json`
  declares a `model` the package does not
- **THEN** the warm-up's delivery stands, and that request fails as `config-invalid` naming both models

### Requirement: A warm-up is best effort

A script warm-up SHALL be best effort: no script or a delivery that raises, expires or loses
its delimiters SHALL record no new digest, end no control session and trigger no retry for
that warm-up. A lost REPL handle SHALL leave the control handle/session intact. Warm-up
SHALL perform no control read; enumeration cache fill is a separate control turn governed
by the normal control-session failure rules. No status member SHALL describe warmth.

#### Scenario: A broken script fails no request

- **WHEN** the warmed script raises and a device list follows
- **THEN** list answers normally, and the next call reports the script's own failure

#### Scenario: A warm-up is not retried

- **WHEN** a script warm-up failed and later sweeps enumerate the same live session
- **THEN** no further script warm-up is enqueued for that trigger

#### Scenario: A warm-up that lost its REPL keeps the session

- **WHEN** a warm-up's REPL exchange ends without both delimiters
- **THEN** only its REPL handle is dropped; the control handle stays held and a later call can deliver again

#### Scenario: A control read the warm-up cannot finish changes nothing

- **WHEN** enumeration cache fill has no usable package for the script warm-up
- **THEN** no script is delivered and no digest is recorded; subsequent requests judge the
  available cache/session result under their own rules, not by a warm-up control read

### Requirement: A delivery without a call is one delivery

A warm-up whose delivery is due SHALL send only the script: one raw-REPL turn framed like a call's
delivery, the soft reset included, under the 5 s budget the exchanges share and the 1 s bounds entering,
resetting and leaving, with the reply's output discarded. Its digest SHALL follow the call's rule:
recorded only when the reply arrived inside the budget with an empty stderr.

#### Scenario: The warm exchange sends the script alone

- **WHEN** a warm-up's delivery is due
- **THEN** the board receives the reset's empty `Ctrl-D` and then the script between `Ctrl-A` and `Ctrl-D`, and no `<FUNCTION>()`

#### Scenario: A warm delivery's output is discarded

- **WHEN** the warmed script prints while it is being delivered
- **THEN** no output is reported anywhere, and the next call's answer carries only what its function printed

#### Scenario: A warm delivery that raises records nothing

- **WHEN** the warmed script raises
- **THEN** no digest is recorded, and the next call delivers the script again and reports the raise

### Requirement: A call selects its board by alias, hw_id or the only board

The daemon SHALL resolve the call's selector against the enumerated boards: a 16-digit
`hw_id` selects that board. Without a selector it SHALL take the board when exactly one
control port enumerates. The answer SHALL carry the resolved board's `hw_id`. `model` SHALL
NOT be a selector.

#### Scenario: A hardware ID selects its board

- **WHEN** `hand call step --device 05B8FFD649769855 --json` runs
- **THEN** the call runs on that board and the report carries its `hw_id`

#### Scenario: An alias selects its board

- **WHEN** `hand call step --device front-lock --json` runs and a board publishes a package whose `model` is `front-lock`
- **THEN** the call fails as `channel-not-found`, because a `model` is not a selector

#### Scenario: An alias wins over another board's hw_id

- **WHEN** two boards enumerate and the selector is a 16-digit `hw_id`
- **THEN** the board that enumerates under that `hw_id` is called, and the other is not

#### Scenario: The only board answers a call without a selector

- **WHEN** exactly one control port enumerates and `hand call step` runs with no `--device`
- **THEN** the call runs on that board and reports its `hw_id`

#### Scenario: An absent configured board does not decide

- **WHEN** the request's `.hand/plugin.json` names one `model` and the sole enumerated board's valid package names another
- **THEN** selection identifies the enumerated board, but resolution fails as `config-invalid`
  naming the local path and both models; neither local nor board script is run

### Requirement: A selection that names no single board uses an existing kind

A selector that matches no enumerated `hw_id`, and a bench with no control port, SHALL fail
as `channel-not-found`. Without a selector, more than one control port SHALL fail as
`channel-attribution-ambiguous` naming the candidate boards. Each failure SHALL hint the
command step that names one board, SHALL add no error kind, and SHALL leave every board
uncalled.

#### Scenario: Two boards fail without a selector

- **WHEN** two control ports enumerate and `hand call step` runs with no `--device`
- **THEN** it fails as `channel-attribution-ambiguous` naming both boards and hinting `--device`, and neither board is called

#### Scenario: An empty bench fails without a selector

- **WHEN** no control port enumerates and `hand call step` runs with no `--device`
- **THEN** it fails as `channel-not-found` hinting `--device`, prints nothing on stdout, and exits non-zero

#### Scenario: A selector that names nothing is refused

- **WHEN** `--device` spells no enumerated `hw_id`
- **THEN** it fails as `channel-not-found` naming the spelling and hinting the accepted form, and no board is called

#### Scenario: An alias to an absent board is refused

- **WHEN** `--device` spells a `model`, or any non-16-hex spelling, however many boards enumerate
- **THEN** it fails as `channel-not-found` naming the spelling and hinting the 16-digit form, and no port is opened

### Requirement: A turn that delivers nothing resets nothing

A turn that delivers no script SHALL send no soft reset, so the VM keeps the globals, functions and
heap the delivery before it built: a call whose script bytes match the held digest, and a warm-up whose
bytes match it, both leave the board alone. A changed script SHALL still reach a VM that holds nothing
from the script before it.

#### Scenario: A digest hit sends no reset

- **WHEN** the script is unchanged and a call reports `injected: false`
- **THEN** no empty `Ctrl-D` preceded that call, and a counter the script defines continues from its last value

#### Scenario: A warmed board's first call resets nothing

- **WHEN** a warm-up delivered these exact bytes and a call follows it
- **THEN** the answer reports `injected: false` and no reset precedes the call

#### Scenario: A changed script meets a VM that holds nothing

- **WHEN** the new script keeps a function that calls a name the previous script defined and this one does not, and the new bytes are delivered
- **THEN** that name is gone, so calling the function raises `NameError` rather than reaching the old definition

### Requirement: The soft reset is bounded and its failure belongs to the port

The soft reset's handshake - the empty `Ctrl-D` and the raw prompt it answers with - SHALL be bounded
by 1 s, outside the 5 s budget. A prompt that does not arrive in time SHALL be a lost REPL port: the
handle and its digest are dropped, the board's session stays held, a call fails as `channel-offline`,
and a warm-up reports nothing.

#### Scenario: A reset that never answers is an offline port

- **WHEN** the empty `Ctrl-D` is written and no raw prompt follows within 1 s
- **THEN** the call fails as `channel-offline`, the REPL handle and its digest are dropped, and the session's control port stays held

#### Scenario: A warm-up's lost reset is silent

- **WHEN** a warm-up's handshake answers no prompt within its bound
- **THEN** no answer changes, the REPL handle and its digest are dropped, and the session survives for the next request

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
- **THEN** it fails as `config-invalid` naming the document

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

### Requirement: The download command is an argv template

A target's `command` SHALL be a required non-empty string array. Its first element SHALL
be neither empty nor all ASCII whitespace; later elements MAY be empty. Later rendered
arguments SHALL remain verbatim.

#### Scenario: A valid command template

- **WHEN** a UART target commands `["esptool.py", "--port", "{port}", "write_flash", "0x0", "{image}"]`
- **THEN** the document validates and retains the argv template

#### Scenario: The command is empty

- **WHEN** command is absent, empty, or starts with an empty/all-ASCII-whitespace string
- **THEN** it fails as `config-invalid` naming the document

#### Scenario: An element after the first is empty

- **WHEN** command is `["prog", ""]`
- **THEN** it validates because an empty argument is legitimate

### Requirement: The download command's placeholders

`{port}`, `{baud_rate}` and `{image}` MAY repeat anywhere; `{tool_dir}` MAY occur only after the first
element. Unpaired braces, unknown placeholders, first-element `{tool_dir}`, or port/baud
placeholders on a no-UART target SHALL fail as `config-invalid` naming document/target
and refused placeholder.

#### Scenario: An unknown placeholder

- **WHEN** an element uses `{baud}` or `{Image}`
- **THEN** it fails as `config-invalid` naming the document and placeholder

#### Scenario: Braces do not pair

- **WHEN** an element carries `{port` or `port}`
- **THEN** it fails as `config-invalid` naming the document

#### Scenario: Validation does not need an installed tool

- **WHEN** offline plugin check validates a structurally valid probe-rs target with no installed tool
- **THEN** it succeeds without resolving or starting a tool

#### Scenario: A resource placeholder is allowed in an argument

- **WHEN** command is `["probe-rs", "run", "--chip-description-path", "{tool_dir}/targets/chip.yaml", "{image}"]`
- **THEN** it validates and retains every argument

#### Scenario: A resource placeholder cannot choose its own executable

- **WHEN** the first element contains `{tool_dir}` alone or in other text
- **THEN** loading/checking fails naming the document, target and placeholder without starting a tool

#### Scenario: Placeholder names remain case-sensitive

- **WHEN** an argument contains `{Tool_dir}` or `{toolDir}`
- **THEN** it fails through unknown-placeholder `config-invalid`

#### Scenario: A valid resource template needs no installed resource

- **WHEN** offline plugin check sees a valid resource template with no installed tool or resource
- **THEN** it succeeds without executable or resource lookup

#### Scenario: A UART placeholder requires a UART target

- **WHEN** a target omits channel and any command element uses `{port}` or `{baud_rate}`
- **THEN** loading/checking fails as `config-invalid` naming document, target and placeholder before lease grant, hooks or programmer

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

### Requirement: `hand download` asks `channel.lend` for the board

`hand download [<IMAGE>] [--device <DEVICE>] [--target <TARGET>] [--json]` SHALL ask
`channel.lend` to select the board and resolve its product document/target using the
requesting cwd, with IPC `channels` omitted for automatic download mode. It SHALL
read no local product document itself and add no IPC method, board method or error kind.

#### Scenario: The CLI lets the daemon select and resolve

- **WHEN** `hand download` runs from a working directory and the daemon answers its lend
- **THEN** the CLI sent `channel.lend` with `channels` omitted and its requesting cwd, and read no local product document itself

### Requirement: `hand download` renders the document's download block

After the lend result the CLI SHALL validate the host image, render argv and run hooks/programmer under
one board download lease with optional UART borrowing. It SHALL retain the eleven report
members; channel/port SHALL be null for a no-UART target.

#### Scenario: A product with a download block is flashed

- **WHEN** the resolved document declares a usable download target, the image is valid and its programmer can run
- **THEN** the command renders that target's argv, runs it and reports `exit_code` `0`

#### Scenario: A failure keeps an existing kind

- **WHEN** any step fails
- **THEN** the command reports an existing kind, prints no success object and exits nonzero

### Requirement: The download arguments are screened before anything is read

The argument parser SHALL reject an `<IMAGE>`, `--device` or `--target` spelled as
the empty string, and an `<IMAGE>` made only of ASCII whitespace, with exit status
`2`. No file, socket or port SHALL be touched before that decision.

#### Scenario: An empty argument exits 2

- **WHEN** `<IMAGE>`, `--device` or `--target` is `""`, or `<IMAGE>` is `" "`
- **THEN** the command exits `2` with no command output

### Requirement: A download selects a configured DUT by alias or hardware ID

With `--device`, the command SHALL select the enumerated board whose `hw_id` equals it, and a
spelling matching no enumerated board SHALL fail as `channel-not-found`. A board that
publishes no valid package SHALL NOT be selected, because a download needs a document.
Selection SHALL ask the daemon, which resolves against its enumeration and package cache.

#### Scenario: An unmatched selector fails

- **WHEN** `--device` matches no enumerated `hw_id`
- **THEN** the command fails as `channel-not-found`, naming the selector

#### Scenario: The alias wins over a hardware ID

- **WHEN** `--device` spells a `model` that one enumerated board publishes
- **THEN** the command fails as `channel-not-found`, because a `model` is not a selector

#### Scenario: An unpublished board is refused

- **WHEN** `--device` names an attached board that publishes no package
- **THEN** the lend request fails as `config-invalid` hinting `hand device setup` before any
  lease is granted, and no download hook or programmer runs

### Requirement: A download without a selector needs one online configured DUT

Without `--device`, exactly one enumerated board SHALL be selected. None SHALL fail as
`channel-not-found`; several SHALL fail as `channel-attribution-ambiguous` naming every
candidate.

#### Scenario: The bench has one configured DUT

- **WHEN** `--device` is omitted and one board enumerates
- **THEN** that board is selected

#### Scenario: Several configured DUTs and one online

- **WHEN** `--device` is omitted and several boards enumerate
- **THEN** the command fails as `channel-attribution-ambiguous` naming every candidate, because
  a download cannot choose among boards without a selector

#### Scenario: No single board can be selected

- **WHEN** no board enumerates, or several do and no selector was given
- **THEN** the command fails as `channel-not-found` or `channel-attribution-ambiguous`, naming
  what it found

### Requirement: A download requires the document's download block

The document the resolution rule selects SHALL declare the `download` block with `targets`.
A resolution failure, a missing block and a block without `targets` SHALL each fail as
`config-invalid` naming the document or the package path inside `channel.lend`, before any
lease is granted or channel handle closes.

#### Scenario: The document declares no block

- **WHEN** the resolved document loads and declares no `download`
- **THEN** the command fails as `config-invalid` naming the document

#### Scenario: The configuration names no document

- **WHEN** no `.hand/plugin.json` exists and the board publishes no package
- **THEN** the command fails as `config-invalid` naming `/product/plugin.pkg` and hinting
  `hand device setup`

#### Scenario: The board publishes nothing usable

- **WHEN** no `.hand/plugin.json` exists and the board's package fails validation
- **THEN** the command fails as `config-invalid` naming `/product/plugin.pkg` and the stored
  reason

#### Scenario: The block declares no targets

- **WHEN** the resolved document declares `download` but no `targets`
- **THEN** the command fails as `config-invalid`, naming the document

### Requirement: The download image is the command's or the document's

The image SHALL be `<IMAGE>` resolved against the working directory when given, else the
selected target's `image` resolved against the local document's directory. When the document
is the board's package, a declared `image` SHALL NOT be resolvable and `<IMAGE>` SHALL be
required. When neither is usable the command SHALL fail as `config-invalid` naming the
document.

#### Scenario: The command-line image wins

- **WHEN** `<IMAGE>` is given and the selected target also declares `image`
- **THEN** `<IMAGE>` is used, resolved against the working directory

#### Scenario: The document's image is used

- **WHEN** `<IMAGE>` is omitted, the local document is selected and its target declares `image`
- **THEN** the path resolved against that document's directory is used

#### Scenario: The board's document cannot resolve an image

- **WHEN** `<IMAGE>` is omitted and the document is the board's package
- **THEN** the command fails as `config-invalid` naming `/product/plugin.pkg` and hinting that
  `<IMAGE>` names the file, before any download hook or programmer; an acquired lease is released

### Requirement: The download image is settled inside the lease

The chosen path SHALL be made absolute, and SHALL exist, be a regular file and be
readable; any other answer SHALL fail as `config-invalid` naming that path. Image validation
SHALL occur after the resolved lend result and before any download hook or programmer.
Every failure after a lease was acquired SHALL release it exactly once, preserving the
image failure's kind even if release also fails.

#### Scenario: An unusable image is refused

- **WHEN** the chosen path is absent, not a regular file or unreadable
- **THEN** the command fails as `config-invalid` naming that path before any download hook
  or programmer, and an acquired lease is released exactly once

### Requirement: The download channel and baud rate are the bench's

When the selected target declares `channel`, it SHALL resolve to one canonical channel
through the resolved document alone, with that entry's `baud_rate` or default 115200.
The daemon SHALL preflight the bound channel inside lend; the CLI SHALL NOT issue a
channel-list request. When `channel` is absent, no UART or baud rate SHALL be selected,
no CH344 attribution SHALL be required and no UART handle SHALL close.

#### Scenario: An alias resolves to its canonical channel

- **WHEN** the selected target's `channel` is an alias one channel entry declares
- **THEN** the lease names that entry's canonical channel

#### Scenario: The DUT overrides the document's baud rate

- **WHEN** the local `.hand/plugin.json` matches the board's package and declares `baud_rate` 115200
  where the package's manifest declares 921600
- **THEN** `{baud_rate}` renders `115200`, because the local document is the resolved one

#### Scenario: The bench does not carry the channel

- **WHEN** the daemon's channel list has no row for the resolved channel
- **THEN** a target declaring that channel fails as `channel-not-found` before lease grant,
  hooks or programmer; a target with no channel has no such prerequisite

#### Scenario: SWD uses no HAND UART

- **WHEN** the selected target omits `channel` and uses probe-rs over SWD, with no CH344 bound
- **THEN** lend may succeed with no UART channels, and no port or baud rate is fabricated

### Requirement: An offline channel is refused before the lease

For a download target declaring `channel`, the daemon SHALL reject its offline UART as
`channel-offline` and its lent/reserved UART as `channel-lent` before lease grant. Neither
failure SHALL run hooks or programmer; direct groups retain their offline allowance.
A target omitting `channel` SHALL bypass UART attribution/offline checks, not board selection,
valid-package/document/target validation or board-level download exclusivity.

#### Scenario: An offline channel is refused before the lease

- **WHEN** the selected download channel is offline
- **THEN** lend fails as `channel-offline` before lease grant, with no hook or programmer

#### Scenario: A lent channel is the lend's decision

- **WHEN** the selected download channel is already lent
- **THEN** the command forwards the lend's `channel-lent` refusal without programming

### Requirement: A download holds one lease across its programmer

The command SHALL hold one board download lease with holder `download` and selected
`hw_id`, optionally borrowing the target's UART. It SHALL render argv from settled facts,
resolve the executable once, derive referenced tool resources from it and run with no shell
or splitting.

#### Scenario: Tool resolution fails inside the lease

- **WHEN** the pre-hook succeeded or was skipped and executable resolution fails
- **THEN** config-invalid wins, no child/post-hook runs and release occurs exactly once, even if release fails

#### Scenario: Directory derivation fails inside the lease

- **WHEN** pre-hook succeeded or was skipped and the selected resource-using executable has no nonempty parent
- **THEN** config-invalid wins, child/post-hook do not run and release occurs exactly once

#### Scenario: A selected resource-using tool cannot start

- **WHEN** the selected executable cannot start and command uses tool_dir
- **THEN** config-invalid names requested program, selected path and reason, tries no alternative, skips post-hook and releases exactly once

### Requirement: Download hooks run in order on the leased board

Pre-hook SHALL precede tool lookup/child; post-hook SHALL follow a successful
child. Only hooks explicitly declared by the selected target SHALL execute. Hooks SHALL
run on the leased board, discard output and stop the sequence on failure, whether or not
a UART is borrowed.

#### Scenario: The whole sequence runs in order

- **WHEN** both hooks are declared and the programmer exits 0
- **THEN** the sequence is lend, pre-hook device.run, child, post-hook device.run, release; the lease remains held throughout

#### Scenario: A failed pre-hook stops the child

- **WHEN** pre-hook device.run fails
- **THEN** no programmer runs and that failure's kind is reported

#### Scenario: A failed child skips the post-hook

- **WHEN** the child exits nonzero
- **THEN** no post-hook runs

#### Scenario: The pre-hook precedes discovery even with a resource placeholder

- **WHEN** command uses tool_dir, tool discovery would fail and the pre-hook fails first
- **THEN** the hook failure wins; discovery/child/post-hook are not reached and release occurs exactly once

#### Scenario: SWD retains power hooks and ownership

- **WHEN** a no-UART target uses power_on, probe-rs over SWD and power_off
- **THEN** those steps retain their order and one board lease, with no UART closure or target UART communication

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

A selected target that declares `pre_download` or `post_download` SHALL have that
name called on the board the lease named, whatever the script contains; a script that
lacks it makes the call fail, and that failure is reported.

#### Scenario: A declared hook always runs

- **WHEN** the selected target declares `post_download` and the script does not define it
- **THEN** the call is made and its failure is reported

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

A child that cannot be started SHALL fail as `config-invalid` naming the requested
program, selected path when resolved, and startup reason. A child exiting non-zero,
or on Unix dying of a signal, SHALL fail as `device-provision-failed` naming its
status and including the kept last 2000 bytes of each non-empty stream, and no
post-hook SHALL run. Missing `success` evidence at exit `0` SHALL fail the same way.
Neither startup nor child failure SHALL retry another tool candidate.

#### Scenario: A failing programmer is reported

- **WHEN** the programmer exits `1` after writing an error message
- **THEN** the command fails as `device-provision-failed` carrying the status and that
  message's tail

#### Scenario: A programmer that cannot start is a local fault

- **WHEN** the argv's program does not exist
- **THEN** the command fails as `config-invalid` naming the program and releases the
  lease

#### Scenario: A programmer is ended by the platform on Windows

- **WHEN** a programmer is ended by the platform on Windows, which reports an exit
  code and no signal
- **THEN** the command fails as `device-provision-failed` naming that code, without
  claiming a signal death

#### Scenario: A successful status without its evidence is a failure

- **WHEN** the programmer exits `0` and a declared stream does not carry its text
- **THEN** the command fails as `device-provision-failed` naming the target, the stream, the text and status `0`, quotes each stream's kept tail, and runs no post-hook

#### Scenario: A broken bundled tool is not replaced by a PATH tool

- **WHEN** a unique bundled tool is selected but cannot start, and a working tool of the same name exists in PATH
- **THEN** the command reports `config-invalid` naming the command, bundled path and reason, hints at repairing the installation or using an explicit path, never starts the PATH tool, and releases the lease exactly once

#### Scenario: A failed bundled run is not retried

- **WHEN** the selected bundled programmer exits non-zero and another version exists in PATH
- **THEN** the original `device-provision-failed` is reported, the PATH tool and post-hook do not run, and the lease is released exactly once

### Requirement: A malformed targets member is refused

Non-array/empty `targets`, a non-object element, and an element missing `name` or `command`
SHALL fail as `config-invalid`. Member/array failures SHALL name the document; an element
failure SHALL also name that target by name when available, otherwise by index.
Omitting `channel` SHALL NOT be a missing-required-member failure.

#### Scenario: targets is not an array

- **WHEN** `targets` is a string or an object
- **THEN** it fails as `config-invalid` naming the document and `targets`

#### Scenario: targets is empty

- **WHEN** `targets` is `[]`
- **THEN** it fails as `config-invalid` naming the document and `targets`

#### Scenario: A target is not an object

- **WHEN** a target element is a string, array or null
- **THEN** it fails as `config-invalid` naming the document and element index

#### Scenario: A target omits a required member

- **WHEN** a target omits `name` or `command`
- **THEN** it fails as `config-invalid` naming the document and target by name or index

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

### Requirement: The download block declares targets

`download` SHALL declare `targets`, a non-empty array of objects. Each element SHALL carry
`name` and `command` and MAY carry `channel`, `image`, `pre_download`, `post_download` and
`success`, each judged by its member's rule. Absent target `channel` SHALL mean no HAND UART.
Every other member of the block SHALL be ignored.

#### Scenario: Two targets validate

- **WHEN** `download.targets` declares `boot` and `app`, each with its own channel and command
- **THEN** the document validates and reports both in declaration order

#### Scenario: A target is complete on its own

- **WHEN** a named target declares `channel` `serial:0` and `command` `["prog"]` while the block declares nothing else
- **THEN** it carries those values, with no member inherited from the block

#### Scenario: An unknown member of the block is ignored

- **WHEN** the block declares valid `targets` and an unimplemented member such as `channel` or `erase`
- **THEN** that member is ignored and does not supply a target's channel

#### Scenario: The block declares no targets

- **WHEN** the block declares no `targets`
- **THEN** it fails as `config-invalid` naming the document and `targets`

#### Scenario: Unknown member inside a target is ignored

- **WHEN** a valid target carries an unimplemented member such as `erase`
- **THEN** that member is ignored and the document validates

#### Scenario: A target's channel follows the rule

- **WHEN** a target declares `channel` `probe` and this document declares no such alias
- **THEN** it fails as `config-invalid` naming the document and `probe`

#### Scenario: A no-UART target is complete

- **WHEN** a target declares `name` and a valid SWD `command` without `channel`
- **THEN** it validates, including as a published manifest, and uses no HAND UART

#### Scenario: A target carries evidence beside its command

- **WHEN** a target declares `name`, `command` and `success`
- **THEN** it validates and reports all three

### Requirement: A download selects the declared target

The daemon SHALL select a declared target by exact `--target` match inside `channel.lend`.
Without the flag, exactly one declared target SHALL be required. Unknown or ambiguous
selection SHALL fail as `config-invalid` naming the option and declared names before a
lease is granted, handles close or the host image is inspected.

#### Scenario: An explicit target is selected

- **WHEN** the document declares `boot` and `app` and `--target app` is given
- **THEN** the lend result selects `app`'s channel, command, image and hooks, and download reports `app`

#### Scenario: One declared target needs no flag

- **WHEN** the document declares exactly one target and `--target` is omitted
- **THEN** that target is selected and reported

#### Scenario: Several declared targets need a choice

- **WHEN** the document declares two targets and `--target` is omitted
- **THEN** lend fails as `config-invalid` naming both targets before a lease is granted or handles close

#### Scenario: An unknown target is refused

- **WHEN** `--target nope` is given and the document declares `boot` and `app`
- **THEN** lend fails as `config-invalid` naming `--target`, `boot` and `app`, without acquiring a lease

#### Scenario: Target names match exactly

- **WHEN** the document declares `app` and `--target APP` is given
- **THEN** lend fails as `config-invalid` because no target is named `APP`

#### Scenario: Selection precedes the image

- **WHEN** `--target nope` is given and the image path does not exist
- **THEN** target selection fails before the host image is inspected or a lease is granted

### Requirement: A download reports eleven members

JSON SHALL report in order dut, hw_id, target, channel, port, image, pre_download,
post_download, exit_code, stdout and stderr. All are strings except nullable hooks,
nullable channel/port and integer exit_code; captured bodies SHALL decode lossily as UTF-8.
UART downloads SHALL report string channel/port; no-UART downloads SHALL report null.
Nothing SHALL print before the last step succeeds.

#### Scenario: A named target reaches the report

- **WHEN** target app succeeds
- **THEN** target is the third member/line and names app

#### Scenario: A no-UART report preserves its shape

- **WHEN** a no-UART target succeeds
- **THEN** JSON retains eleven members with channel/port null, and text uses `channel: -` and `port: -`

#### Scenario: A failure prints no partial object

- **WHEN** any step fails after image settlement
- **THEN** stdout stays empty

### Requirement: The download's text report mirrors the JSON

Text SHALL report the same facts as name/value lines, using `-` for absent fields and
omitting captured bodies.

#### Scenario: Both modes report the same facts

- **WHEN** success is repeated in text and JSON
- **THEN** both report the same DUT, hardware ID, target, channel, port, image, hooks and exit_code

#### Scenario: A skipped hook is absent in both modes

- **WHEN** the selected target declares neither hook
- **THEN** JSON carries null and text carries `-` for both

### Requirement: Download executable paths bypass name lookup

A rendered executable that is absolute, contains a native directory separator, or has a native path prefix SHALL bypass bundled and PATH name lookup. Explicit relative paths SHALL retain their working-directory-relative execution behavior. The command SHALL neither expand `~` or environment variables nor rebase executable paths to the product document.

#### Scenario: An absolute path overrides a bundled tool

- **WHEN** the command names an absolute executable path and a bundled tool has the same filename
- **THEN** only the explicitly named executable is started with the declared arguments

#### Scenario: A relative path keeps its old base

- **WHEN** the command names `./custom/probe-rs` or a native equivalent and the product document is elsewhere
- **THEN** the executable is taken relative to the working directory, not from the document, bundle or PATH

#### Scenario: A missing explicit path does not fall back

- **WHEN** an explicitly named executable path is absent but a same-name bundled or PATH tool exists
- **THEN** the command fails as `config-invalid` and starts neither alternative

### Requirement: Bare download commands prefer the paired installation

For a rendered executable that is a bare filename, `hand download` SHALL search `tools/<package>/<filename>` beside the resolved running Hand executable before searching PATH. Only direct package directories and files directly within them SHALL participate. Package-directory names SHALL NOT affect priority. Lookup SHALL NOT consult another Hand installation, the home directory, the product directory or arbitrary descendants.

#### Scenario: An installed tool needs no PATH setup

- **WHEN** the installation contains exactly one matching native probe-rs binary under a direct package directory and PATH contains none
- **THEN** a target command beginning with `probe-rs` starts that bundled binary

#### Scenario: The bundle wins over PATH

- **WHEN** one bundled tool and a PATH tool match the same bare command
- **THEN** only the bundled tool runs

#### Scenario: The running installation decides

- **WHEN** two Hand installations have different tools and the command runs from the second installation, even with HOME pointing to the first
- **THEN** only the second installation's bundle participates

#### Scenario: Package renaming and working-directory changes do not matter

- **WHEN** a single package directory is renamed, or the same installed Hand is run from another directory
- **THEN** the same bare command still locates its bundled tool without a product configuration change

#### Scenario: Tool resources are not executable candidates

- **WHEN** a matching filename exists only below a package's `targets` directory or is a directory rather than a regular file
- **THEN** it is not selected as a bundled executable

### Requirement: Bare commands support native executable filenames

Bundled and PATH lookup SHALL support native executable filenames on Windows and Linux. On Windows an extensionless bare name SHALL locate its `.exe` filename, and a name already carrying an extension SHALL be used without adding a second extension. On Linux the bare filename SHALL be used as written. No shell, file association or implicit interpreter SHALL be introduced.

#### Scenario: Windows does not require an exe suffix

- **WHEN** the installed file is `probe-rs.exe` and the command begins with `probe-rs`
- **THEN** Windows starts that file without a user-supplied suffix

#### Scenario: A Windows suffix is not repeated

- **WHEN** the command begins with `probe-rs.exe` and that bundled file exists
- **THEN** Windows selects `probe-rs.exe`, not `probe-rs.exe.exe`

#### Scenario: Linux offers the same bare-command capability

- **WHEN** the native Linux installation contains the executable file `probe-rs`
- **THEN** the same command beginning with `probe-rs` selects that binary

### Requirement: Bundled ambiguity and discovery errors fail closed

Several matching bundled regular files SHALL fail as `config-invalid`, naming the command and candidate paths in stable order, without selecting a version or falling back to PATH. An absent tools directory or no match SHALL permit PATH lookup. A discovery failure other than absence SHALL fail as `config-invalid`, naming the affected path and reason rather than pretending the bundle is empty.

#### Scenario: Duplicate packages are not ordered into a winner

- **WHEN** two direct package directories contain a matching binary and PATH also has a match
- **THEN** the command lists both bundled candidate paths, hints at removing the ambiguity or using an explicit path, runs no programmer and releases the lease exactly once

#### Scenario: An absent bundle is compatible with PATH tools

- **WHEN** the running Hand has no sibling tools directory and PATH contains the requested programmer
- **THEN** the PATH programmer runs

#### Scenario: Broken discovery does not choose a different version

- **WHEN** bundle discovery cannot inspect the tools location because of an I/O failure or an invalid directory layout
- **THEN** `config-invalid` names that location and reason, no PATH tool runs, and the lease is released exactly once

### Requirement: PATH fallback does not add implicit search locations

When no bundled file matches, the command SHALL search the caller's PATH entries in order and start a selected executable by an absolute path. It SHALL NOT add implicit working-directory, Hand-directory or system-directory searches. Relative or empty PATH entries SHALL retain their native explicitly configured meaning. An unset PATH SHALL supply no fallback entries.

#### Scenario: An independently installed tool remains usable

- **WHEN** no bundled tool matches and two PATH directories contain usable native executables of that name
- **THEN** the first PATH match runs with the rendered arguments

#### Scenario: A local same-name file is not implicitly used

- **WHEN** no bundled or PATH tool matches but the working directory or Hand executable directory holds a same-name tool and neither directory is configured in PATH
- **THEN** the command reports a missing tool rather than starting that file, on Windows as well as Linux

#### Scenario: A configured local PATH entry is an opt-in

- **WHEN** no bundle matches and PATH explicitly includes the working directory or a relative directory holding the executable
- **THEN** that PATH entry participates at its configured position

### Requirement: Missing tool diagnostics offer recovery

A missing bare command SHALL fail as `config-invalid`, naming the requested command and paired tools search location, explaining that neither bundled tools nor PATH provided it, and hinting at repairing the Hand tools installation, installing the tool in PATH, or supplying an explicit path. The failure SHALL print no stdout payload and SHALL retain the lease-release contract.

#### Scenario: Nothing provides the requested tool

- **WHEN** the command names `probe-rs` and no bundled or PATH file matches
- **THEN** the error identifies `probe-rs` and the tools search location, provides the recovery hint, stdout stays empty, and the lease is released exactly once

### Requirement: Executable resolution leaves the environment and report unchanged

Tool lookup SHALL NOT mutate the parent environment, persistent PATH, or the programmer's inherited PATH and working directory. It SHALL add no flags, error kinds or success-report members, and SHALL preserve the existing hook, argument, I/O and cleanup contracts. Automatic resource-argument injection, tool installation/version management, terminal aliases and other Hand callers are outside this capability.

#### Scenario: Arguments remain independent values

- **WHEN** a bundled programmer receives rendered arguments containing spaces, non-ASCII text, empty strings or shell metacharacters
- **THEN** every argument after the executable arrives unchanged and separately, without shell interpretation

#### Scenario: Lookup does not alter a tool's environment

- **WHEN** the caller supplies PATH and a working directory and a bundled tool runs
- **THEN** the programmer inherits those values unchanged

#### Scenario: Existing output contracts survive lookup

- **WHEN** a bundled programmer succeeds in text or JSON mode
- **THEN** the same eleven-member report and existing streaming/capture rules apply, with no added executable-path member or lookup-progress output

### Requirement: The tool directory belongs to the selected executable candidate

`{tool_dir}` SHALL be the native parent path of the exact executable candidate passed
to process creation. It SHALL retain that candidate's source-specific absolute or
relative base. Derivation SHALL NOT canonicalize the selected tool again, follow its
link target for a different directory, rebase to the document or alter lookup priority.

#### Scenario: The bundled winner also supplies the resources

- **WHEN** one bundled `tools/<package>/probe-rs` candidate wins over a PATH tool
- **THEN** `{tool_dir}` is the bundled candidate's parent under the resolved Hand installation, not the PATH tool's directory

#### Scenario: The first PATH match supplies an absolute directory

- **WHEN** no bundled candidate matches and the first usable PATH entry supplies the executable
- **THEN** `{tool_dir}` is the absolute parent of that selected PATH candidate, including when the entry was explicitly relative or empty

#### Scenario: An explicit path retains its execution base

- **WHEN** the executable is explicitly `./custom/prog`, or `C:tools\probe-rs` on Windows
- **THEN** `{tool_dir}` is respectively `./custom`, or `C:tools`, without making it absolute or rebasing it to the document

#### Scenario: A candidate link is an entry rather than a new resource root

- **WHEN** a selected candidate path is a symbolic link to an executable in another directory
- **THEN** `{tool_dir}` names the parent of the candidate path, not the parent of the link target

#### Scenario: Absolute does not mean a second canonicalization

- **WHEN** the selected PATH candidate includes `..`, or a bundled package directory is a link
- **THEN** directory derivation retains the selected candidate's native parent path instead of resolving it to another spelling

### Requirement: Tool-directory derivation is demanded only by its placeholder

A command without an original `{tool_dir}` argument SHALL NOT gain a tool-directory
validation step. When an original argument references it and the selected candidate
has no parent or an empty parent path, the command SHALL fail as `config-invalid`
naming the requested program, selected candidate and `{tool_dir}`; it SHALL NOT panic,
substitute an empty value or silently use the working directory.

#### Scenario: A directory-less candidate is not repaired

- **WHEN** the explicit candidate is `.` or a native root path and an argument references `{tool_dir}`
- **THEN** a missing or empty parent produces the specified `config-invalid` failure inside the lease

#### Scenario: Existing startup failures are not replaced by a directory check

- **WHEN** the same explicit candidate has no usable parent but the original command has no `{tool_dir}` argument
- **THEN** it reaches the existing explicit-path startup behavior without a new parent-directory validation

#### Scenario: A Windows drive prefix is a non-empty parent

- **WHEN** the selected explicit path is `C:probe-rs.exe` on Windows
- **THEN** its `{tool_dir}` value is `C:`; Hand neither rejects it as empty nor substitutes `C:.` or an absolute drive directory

### Requirement: Tool-directory substitution preserves surrounding literal text

An argument SHALL substitute each placeholder within its original template and retain
all other text literally. `{tool_dir}` SHALL NOT cause path joining, separator rewriting,
option parsing, tilde or environment expansion, resource searching or containment checks.
Windows, Linux and macOS SHALL apply the same substitution rule using their native
selected directory values.

#### Scenario: A separator in the template stays literal

- **WHEN** the directory value is `C:\Hand\tools\probe` and the argument is `{tool_dir}/targets/x.yaml`
- **THEN** Windows passes `C:\Hand\tools\probe/targets/x.yaml` as one argument, not a separator-normalized path

#### Scenario: A native verbatim prefix stays literal

- **WHEN** the selected Windows directory value starts with `\\?\` and the template suffix contains `/targets/x.yaml`
- **THEN** Hand preserves both that prefix and the suffix's forward slashes; it does not promise that every tool accepts that spelling

#### Scenario: Option prefixes and repeated values are ordinary text

- **WHEN** an argument is `--config={tool_dir}/a.yaml;backup={tool_dir}/b.yaml`
- **THEN** both placeholders are substituted within that single argument without interpreting the option, semicolon or paths

#### Scenario: Explicit-drive-relative suffixes are not path-joined

- **WHEN** `{tool_dir}` is `C:` and its template is `{tool_dir}/targets/x.yaml` on Windows
- **THEN** the argument is literally `C:/targets/x.yaml`; Hand does not repair it into a drive-relative resource path

#### Scenario: An argument may leave the directory

- **WHEN** an argument is `{tool_dir}/../shared/chip.yaml`
- **THEN** `..` remains literal and Hand imposes no containment restriction

### Requirement: Download templates render once around one executable selection

After the pre-hook succeeds or is skipped, execution SHALL render the first element
with `{port}`, `{baud_rate}` and `{image}`, resolve that result once, then render later
elements with those values and `{tool_dir}` when referenced. Each element SHALL be
scanned exactly once during execution-time rendering. Inserted values SHALL never be
rescanned or revalidated as templates, and spawning SHALL use the same selected candidate.

#### Scenario: A value containing placeholder text is not a new template

- **WHEN** the selected image path contains literal `{tool_dir}` and an argument contains `{image}`
- **THEN** the substituted image text keeps its literal braces without injecting a tool directory into that value

#### Scenario: A tool directory contains braces

- **WHEN** the selected tool directory contains literal `{image}` or `{tool_dir}`
- **THEN** those characters reach the argument unchanged, without recursive substitution

#### Scenario: The executable may still depend on the original values

- **WHEN** a valid first element uses `{port}`, `{baud_rate}` or `{image}`
- **THEN** those values are substituted once before executable resolution, and literal placeholder-looking text introduced by a value is not refused by a second validation

#### Scenario: Selection and spawning cannot choose different resources

- **WHEN** lookup chooses one executable for a command containing `{tool_dir}`
- **THEN** directory rendering and spawning both use that selection, without a second bundled or PATH lookup

### Requirement: Tool-directory injection retains native path encoding

Injected `{tool_dir}` values SHALL preserve native path bytes or code units when passed
as arguments, including paths not representable as Unicode text. Surrounding UTF-8
JSON template text SHALL remain unchanged. Lossy conversion SHALL be limited to human
diagnostics, not tool-directory argv construction. Existing `{port}`, `{baud_rate}`,
`{image}` and success-report encodings SHALL remain unchanged.

#### Scenario: Native directory units survive injection

- **WHEN** a bundled installation or PATH directory contains a native non-Unicode name and an argument references `{tool_dir}`
- **THEN** the selected executable can receive the exact directory units within that argument, without replacement characters or a UTF-8 conversion failure

#### Scenario: Text and native path data remain one value

- **WHEN** `--config={tool_dir}/targets/chip.yaml` surrounds a non-Unicode directory value with ordinary JSON text
- **THEN** the child receives exactly one native argument with the literal prefix and suffix and the original directory units

### Requirement: Resource availability is the selected tool's responsibility

Hand SHALL NOT precheck a resource referenced through `{tool_dir}` or install, package
or inject one. The selected tool SHALL receive the rendered arguments and decide whether
its resource and path spelling are usable. Resource failures SHALL follow the existing
programmer exit/status and cleanup contracts. This feature SHALL add no HPKG section,
error kind or success-report member and SHALL NOT change inherited PATH or working directory.

#### Scenario: A missing resource is a tool failure rather than a precheck

- **WHEN** the tool starts, receives a nonexistent resource path and exits non-zero for that reason
- **THEN** Hand reports `device-provision-failed` with the existing output tails, skips the post-hook, starts no alternative tool and releases the lease exactly once; a release failure does not replace the tool failure

#### Scenario: A resource-capable installation serves the argument

- **WHEN** the selected bundled, PATH or explicitly named tool receives an accepted resource-path spelling for a file beside that candidate
- **THEN** that tool can read its own installation's resource, not a same-named file beside a losing candidate or in the document directory

#### Scenario: Resource use leaves reporting and environment unchanged

- **WHEN** a command using `{tool_dir}` succeeds in text or JSON mode
- **THEN** the existing eleven-member report and child I/O contracts apply, and the tool inherits the caller's PATH and working directory unchanged

### Requirement: Download hooks are explicit per target

For both local and board sources, download SHALL run only the selected target's explicit
`pre_download`/`post_download` names. Omitted hooks SHALL skip and report null in JSON or
`-` in text. Hooks SHALL NOT be inferred from script text or inherited from elsewhere.
Targets MAY explicitly share functions. Lend SHALL carry declared facts without a script
carrier or effective-hook fields.

#### Scenario: A conventional function does not enable an omitted hook

- **WHEN** the selected target omits its hooks and the resolved script defines top-level pre_download and post_download functions
- **THEN** neither function is called, both hooks are reported absent and the programmer still runs under one checked lease

#### Scenario: Board source follows the same explicit rule

- **WHEN** the cached board script defines conventional hook functions but its selected target declares no hooks
- **THEN** download skips both hooks without a script/package read of its own

#### Scenario: Each target chooses its own hooks

- **WHEN** boot and app declare different hooks and app is selected
- **THEN** only app's declared hooks execute; boot's hooks and undeclared conventional functions do not execute

#### Scenario: Targets may intentionally share hooks

- **WHEN** boot and app both explicitly declare power_on and power_off and either is selected
- **THEN** the selected target calls those shared functions once each in the normal pre/programmer/post order

#### Scenario: A single omitted hook remains skipped

- **WHEN** the target declares only its pre_download hook and the script defines a conventional post_download function
- **THEN** only the declared pre-hook executes and post_download is reported absent

### Requirement: Call arguments follow the frozen scalar ladder

Each positional `<ARG>` SHALL be classified in order before any daemon is contacted: `true`/`True` as `true`; `false`/`False` as `false`; `null`/`None` as `null`; a leading `"` as a JSON string literal (or exit status `2` when malformed); `0x` with 1..16 hex digits fitting `i64` as an integer; a JSON integer without leading zero fitting `i64` as an integer; a finite JSON float as a float; and any other text as a string. Keyword arguments (`key=value`) are deferred.

#### Scenario: Booleans and null match JSON and Python spellings

- **WHEN** `<ARGS>` are `true True false False null None TRUE yes`
- **THEN** the first six parse as `true`, `true`, `false`, `false`, `null`, `null`, and `TRUE` and `yes` parse as strings `"TRUE"` and `"yes"`

#### Scenario: Integers and unsigned hex fit i64 while leading zeros stay strings

- **WHEN** `<ARGS>` are `0 42 -5 0x10 0x7fffffffffffffff 007 05B8FFD649769855 +5 1_000 0X10 0b10 9223372036854775808`
- **THEN** `0`, `42`, `-5`, `0x10` (`16`) and `0x7fffffffffffffff` (`9223372036854775807`) parse as integers, and the remaining seven parse as strings verbatim

#### Scenario: Finite JSON floats parse as floats and non-finite or partial dots stay strings

- **WHEN** `<ARGS>` are `3.3 -0.25 1e3 .5 1. 1e400 nan inf`
- **THEN** `3.3`, `-0.25` and `1e3` (`1000.0`) parse as floats, and `.5`, `1.`, `1e400`, `nan` and `inf` parse as strings verbatim

#### Scenario: Quoted JSON strings force string typing and barewords with equals stay strings

- **WHEN** `<ARGS>` are `"\"100\""` `"\"true\""` `"\"007\""` `dfu` `mode=dfu`
- **THEN** all five parse as strings `"100"`, `"true"`, `"007"`, `"dfu"` and `"mode=dfu"`

#### Scenario: A malformed leading quote fails before any daemon

- **WHEN** an `<ARG>` starts with `"` but is not a single valid JSON string literal, such as `"unterminated`, `"bad\escape"` or `"a"b`
- **THEN** the argument parser rejects the invocation with exit status `2` before any daemon is started or contacted

### Requirement: Negative numbers and hyphenated strings follow parser rules

`hand call` SHALL accept negative decimal integers and floats (such as `-5` and `-0.25`) as positional arguments without `--`, while rejecting unknown flags before `--` with exit status `2`. Arguments after `--` SHALL be accepted as positional arguments even when they start with `-` and SHALL still pass through the scalar ladder.

#### Scenario: Negative decimal numbers need no separator

- **WHEN** `hand call calibrate -5 -0.25` runs
- **THEN** the parser accepts both arguments without `--` and sends `args: [-5, -0.25]`

#### Scenario: Unknown flags before the separator are rejected

- **WHEN** `hand call step --unknown` or `hand call step -x` runs without `--`
- **THEN** the argument parser rejects the invocation with exit status `2` before contacting any daemon

#### Scenario: Hyphenated strings and negative exponents pass after the separator

- **WHEN** `hand call send_flag -- --device -v -1e-3` runs
- **THEN** `--device` and `-v` parse as strings `"--device"` and `"-v"`, and `-1e-3` parses as float `-0.001`

### Requirement: Call arguments are rendered as safe Python literals

The daemon SHALL never interpolate raw caller text into the REPL call expression. It SHALL render each typed `device.run` argument into a deterministic Python literal (`None`, `True`, `False`, base-10 integer, finite float with `.` or `e`, or single-quoted string `'...'` escaping `\`, `'` and control bytes `0x00`..`0x1F` and `0x7F` as ASCII escapes) and send `<FUNCTION>(<arg1>, <arg2>, ...)`.

#### Scenario: Mixed scalar arguments render in positional order

- **WHEN** `device.run` carries `function: "configure"` and `args: [1, true, -0.5, null, "dfu"]`
- **THEN** the daemon sends `configure(1, True, -0.5, None, 'dfu')` followed by `Ctrl-D` on the board's raw REPL

#### Scenario: Quotes and raw-REPL control bytes in string arguments are escaped

- **WHEN** `device.run` carries `function: "echo"` and a string argument containing `'`, `\`, `\n`, `\x03` (`Ctrl-C`) and `\x04` (`Ctrl-D`)
- **THEN** the daemon sends those characters as `\'`, `\\`, `\n`, `\x03` and `\x04` inside `'...'`, so no raw delimiter or interrupt byte is written to the REPL stream and no code injection occurs

#### Scenario: Argument mismatch raises on the board and keeps the digest

- **WHEN** `hand call step 1 2` calls a function defined as `def step(a):`
- **THEN** the call fails as `config-invalid` naming `step` and carrying the board's `TypeError` traceback, stdout stays empty, and the session keeps its delivered script digest

### Requirement: `carriers` overlays the devices attached to a board

`carriers` MAY carry an array of carrier entries, at most one entry per channel
locator, each naming what carries one of the product's channels that the board's
own description does not declare. Each entry SHALL carry `channel`, a locator spelled
as `control-link` defines, and `device`, which SHALL be `attached` or `board`. The
merge of `attached` entries with a board's description is `channel-management`'s;
`board` entries are the firmware's to apply.

#### Scenario: The offline check validates carriers without a board

- **WHEN** `hand plugin check` runs on a document that declares `carriers` and no board is attached
- **THEN** the check validates every carrier entry and reports the package the document would build

#### Scenario: A carrier names a locator beyond today's five

- **WHEN** a document declares `carriers` with one entry for `serial:4` naming a vendor id, a product id and an interface number
- **THEN** the document validates and the host reports that carrier; whether that channel exists is the channels declared for the board, which `channel-management` owns

### Requirement: An `attached` entry names the device and its interface

An `attached` entry SHALL carry a non-zero `vid` and `pid` and an `interface` number,
and MAY carry a `serial` string of printable ASCII.

#### Scenario: A document declares an attached device

- **WHEN** a document declares `carriers` with one `attached` entry for `serial:0` naming a vendor id, a product id and an interface number
- **THEN** the document validates and the host reports that carrier

#### Scenario: An attached entry carries a serial string

- **WHEN** an `attached` entry carries a `serial` string of printable ASCII beside its vendor id, product id and interface
- **THEN** the document validates and the host reports that carrier

### Requirement: A `board` entry names a peripheral and its pins

A `board` entry SHALL carry `peripheral`, the type of a peripheral on the board the firmware can instantiate as a channel, and the pins that peripheral needs, each named by its role; this version defines the peripheral `uart` with the roles `tx` and `rx`. A `board` entry SHALL name no instance: the firmware allocates one.

#### Scenario: A document declares a board peripheral

- **WHEN** a document declares `carriers` with one `board` entry for `serial:4` naming `peripheral` `uart`, `tx` `4` and `rx` `5`
- **THEN** the document validates, the host reads the entry's channel as a `uart` transport, and the host reports that carrier

### Requirement: A carrier carries only its device kind's members

A `board` entry SHALL NOT carry `transport`, `vid`, `pid`, `interface` or `serial` — its
channel's transport is the one its `peripheral` speaks, `uart` for `uart` — and an
`attached` entry SHALL NOT carry `peripheral` or pins.

#### Scenario: A board entry states its transport

- **WHEN** a document declares `carriers` with one `board` entry for `serial:4` carrying `transport` `uart`
- **THEN** the document fails as `config-invalid` naming the file, that entry and `transport`, because the peripheral already states it

#### Scenario: An attached entry carries no peripheral or pins

- **WHEN** an `attached` entry carries `peripheral` or pins
- **THEN** the document fails as `config-invalid` naming the file and that entry

### Requirement: A carrier declares no channel setting

`carriers` SHALL be independent of `channels`: a carrier entry declares no serial setting
and no alias, and a channel entry's settings SHALL NOT decide a carrier.

#### Scenario: A carrier contributes no setting

- **WHEN** a document declares a carrier for `serial:0` and a `channels` entry for `serial:0` at 921600 baud
- **THEN** the carrier contributes no setting and the channel keeps the entry's baud rate

### Requirement: A carrier entry that breaks a rule is refused

A `carriers` entry SHALL NOT name a value that is not a channel locator, SHALL NOT
carry a member its `device` kind does not define, SHALL NOT carry a member of
another type, SHALL NOT carry a zero vendor or product id. A `board` entry SHALL name
a peripheral this version defines and exactly the pins that peripheral's roles
define. A document whose entry breaks one of these rules SHALL fail as
`config-invalid` naming the file and the entry.

#### Scenario: A carrier names the board's own device

- **WHEN** an `attached` entry declares a `channel` the board's own description declares on its own USB device
- **THEN** the document fails as `config-invalid` naming the file and that entry

#### Scenario: A carrier names the board's own vendor and product

- **WHEN** an `attached` entry declares the board's own vendor and product id, such as the vendor id `0x2e8a` and the product id `0x0009`
- **THEN** the document fails as `config-invalid` naming the file and that entry

#### Scenario: A carrier that is not a locator

- **WHEN** a `carriers` entry names the channel `serial:00`
- **THEN** the document fails as `config-invalid` naming the file and that value

#### Scenario: A carrier of an unknown kind

- **WHEN** a `carriers` entry declares `device` `probe`
- **THEN** the document fails as `config-invalid` naming the file and that value

#### Scenario: A carrier with a zero identifier

- **WHEN** an `attached` entry declares a vendor id or a product id of `0`
- **THEN** the document fails as `config-invalid` naming the file and that entry

#### Scenario: Two entries for one channel

- **WHEN** `carriers` declares `serial:0` twice
- **THEN** the document fails as `config-invalid` naming the file and that locator

#### Scenario: A board entry names an unknown peripheral

- **WHEN** a `board` entry declares `peripheral` `i2c`
- **THEN** the document fails as `config-invalid` naming the file, that entry and `peripheral`

#### Scenario: A board entry names a pin the peripheral has no role for

- **WHEN** a `board` entry declares `peripheral` `uart` with `tx`, `rx` and `cs`
- **THEN** the document fails as `config-invalid` naming the file, that entry and `cs`

#### Scenario: A board entry omits a pin

- **WHEN** a `board` entry declares `peripheral` `uart` with `tx` and no `rx`
- **THEN** the document fails as `config-invalid` naming the file, that entry and `rx`

#### Scenario: A board entry names the board's USB identity

- **WHEN** a `board` entry declares `interface`
- **THEN** the document fails as `config-invalid` naming the file and that entry

#### Scenario: A pin out of range

- **WHEN** a `board` entry declares `tx` `256` or `tx` `-1`
- **THEN** the document fails as `config-invalid` naming the file, that entry and `tx`

### Requirement: The channel section carries the carriers the firmware applies

The type-`3` section SHALL be the `board`-device entries of the document's
`carriers`, in document order, each encoded as a CBOR map whose keys appear in the
order `channel`, `peripheral`, then the pins in the order the peripheral's roles
are listed, with text values as text strings and pin numbers as unsigned
integers; an empty array when the document declares none. The section SHALL carry
no transport: the firmware derives it from the peripheral type, as the host does.

#### Scenario: A board carrier is encoded

- **WHEN** a package is built from a document whose `carriers` declare `serial:4` as `peripheral` `uart`, `tx` `4`, `rx` `5`
- **THEN** the channel section is a CBOR array of one map equivalent to `{"channel":"serial:4","peripheral":"uart","tx":4,"rx":5}` with keys in that order

#### Scenario: An attached carrier is not encoded

- **WHEN** a package is built from a document whose `carriers` declare only `attached` entries
- **THEN** the channel section is the empty CBOR array

### Requirement: The channel section is derived from the manifest alone

The section's encoding SHALL use the control link's permitted CBOR subset, so the
firmware reads it with the decoder it already has and parses no JSON. The section
SHALL be derived from the manifest alone, so a package rebuilt from a dumped
document equals the dumped package byte for byte.

#### Scenario: Dump and rebuild reproduce the bytes

- **WHEN** a package is dumped to a directory and `plugin.json` there is checked or set up again
- **THEN** the package built from the dumped document equals the dumped package byte for byte, the channel section included

### Requirement: Package vector is generated into an explicit directory

The plugin-package generator `scripts/generate-plugin-package-fixtures.py` SHALL use only the Python 3 standard library, with no third-party package, and SHALL accept `--write <dir>` to compose `plugin.pkg` into the named directory and `--check <dir>` to compare that directory against its pinned values. It SHALL write no generated package into `openspec/fixtures/plugin-package/`.

#### Scenario: Write targets the named directory

- **WHEN** the plugin-package generator's `--write <dir>` runs with an output directory outside the source tree
- **THEN** `plugin.pkg` is written into that directory, and the fixture source directory is unchanged

#### Scenario: Check refuses missing or different bytes

- **WHEN** the plugin-package generator's `--check <dir>` runs against a directory missing `plugin.pkg` or holding different bytes
- **THEN** it exits non-zero naming the missing file or mismatch

#### Scenario: Generation uses only the standard library

- **WHEN** the plugin-package generator runs in a Python 3 environment with no third-party packages installed
- **THEN** it generates and checks the package without importing a third-party package

#### Scenario: Writing into the source tree is refused

- **WHEN** `--write` names `openspec/fixtures/plugin-package/`
- **THEN** the generator refuses and writes no binary package into the source tree

### Requirement: The call's board failures keep their kinds

A selector naming a board that does not enumerate SHALL be `channel-not-found`, whether or not a
configuration claims it. A `repl:0` stream the board refuses or a channel that is offline, and an
exchange that ends before both delimiters, when the budget did not expire first,
SHALL be `channel-offline`.

#### Scenario: A REPL stream the board refuses

- **WHEN** the board's control session refuses `stream.open` for `repl:0`, or the channel is offline
- **THEN** the command fails as `channel-offline` naming the board and the channel's refusal, and no exchange runs

#### Scenario: An exchange that loses its delimiters

- **WHEN** an exchange ends before both delimiters while its budget remained
- **THEN** the command fails as `channel-offline` and the REPL session state is dropped

### Requirement: Only a clean delivery is recorded

A delivery SHALL be recorded as the session's digest only when its reply arrived inside the budget
with an empty stderr. A delivery that raised, expired or lost its delimiters SHALL record no digest,
so the next call delivers the script again. A changed script SHALL clear the digest before its
delivery is attempted; a dropped exchange state and an ended session SHALL clear it too. A raised call
SHALL keep the digest and the exchange state, whatever the traceback names.

#### Scenario: An injection that raises is delivered again

- **WHEN** the script raises while it is being delivered, and the next call follows after the script was fixed
- **THEN** that next call delivers the script again and records its digest

#### Scenario: A typo costs no reload

- **WHEN** a call fails because the named function is not defined, and the next call names a function the delivered script defines
- **THEN** the second call reports `injected: false` and runs against the state the delivery built

#### Scenario: An expired call keeps the delivery's digest

- **WHEN** the script is delivered successfully and the call that follows outlives the budget
- **THEN** the digest is recorded, and the next call reports `injected: false`

#### Scenario: A dropped exchange state forgets the script

- **WHEN** the delivery's exchange loses its delimiters
- **THEN** the exchange state and its digest are both gone, and the next call runs a fresh exchange and delivers the script again

### Requirement: A board is warmed at its first enumeration

The daemon SHALL warm a board unprompted, once per session for this trigger, at the first
enumeration that reports its control port. The periodic sweep and
`device.status` SHALL count; `device.run`, `device.provision`, `device.read` and
`device.list` SHALL NOT. A session a call already used counts as warmed.

#### Scenario: A board that appears is warmed

- **WHEN** an enumeration reports a board's control port for the first time in a session, and the cached package holds a script
- **THEN** that script is delivered without a call, and the session holds its digest

#### Scenario: The sweep warms without a request

- **WHEN** the board enumerates and no client asks for anything
- **THEN** the periodic sweep warms it, and the first call that follows reports `injected: false`

#### Scenario: A warm-up runs once per session

- **WHEN** a later sweep or request enumerates an already warmed board
- **THEN** no second warm-up is enqueued for that session by this trigger

#### Scenario: A call before a sweep warms nothing

- **WHEN** a call delivers the script and a sweep later enumerates that board
- **THEN** no warm-up is enqueued, so the digest the call recorded is not delivered over

### Requirement: A publish warms the board it published to

After a `device.provision` whose write, read-back and comparison agreed, the daemon SHALL enqueue one
warm-up for that board, carrying the script section of the compared bytes, when the same enumeration
reported its control port. The warm-up SHALL be enqueued before the provision answer is
written, and the answer SHALL NOT wait for it. It SHALL deliver those bytes without reading the board
back or the host's configuration, and send nothing when the held digest matches them.

#### Scenario: A setup warms the bytes it published

- **WHEN** `hand device setup` publishes to a board that enumerates its control port, and the package's script section differs from what the session last delivered
- **THEN** that section is delivered without a read-back, and the next call reports `injected: false`

#### Scenario: The answer does not wait

- **WHEN** a publish enqueues its warm-up
- **THEN** the provision answer carries its confirmed size without waiting for that warm-up

#### Scenario: A publish matching the held digest sends nothing

- **WHEN** the published script section is byte-identical to what the session's last delivery recorded
- **THEN** no reset and no script are sent, and the VM state the earlier delivery built survives

### Requirement: A target's success evidence declaration is validated

A target MAY declare `success`, an object carrying at least one of `stdout` and
`stderr`, each a non-empty, non-blank string. An absent `success` SHALL mean the
target is unverified and exit status alone decides its run. A present `success`
that is not an object (including `null`), names neither stream, or has a member
that is not a string, empty or blank, or over 1 KiB in UTF-8 bytes SHALL fail as
`config-invalid` naming document and target, and the member for member faults.

#### Scenario: A target that declares no evidence is not compared

- **WHEN** a target omits `success` and its programmer exits `0` with arbitrary output
- **THEN** the download succeeds, because nothing was declared to compare

#### Scenario: An empty text is refused rather than credited

- **WHEN** `success.stdout` is `""` or blank
- **THEN** the document fails as `config-invalid` naming the document, the target and `stdout`

#### Scenario: An object that names no stream is refused

- **WHEN** `success` is `{}`
- **THEN** the document fails as `config-invalid` naming the document and the target, because a declaration that demands nothing would verify nothing

#### Scenario: An explicit null is present, not absent

- **WHEN** a target declares `"success": null`
- **THEN** the document fails as `config-invalid` rather than reading the member as absent and silently disabling the rule

#### Scenario: An unimplemented member inside `success` is ignored

- **WHEN** `success` carries a valid `stdout` and an unimplemented member such as `exit_codes`
- **THEN** the document validates and that member has no effect

#### Scenario: A text longer than the tail window is refused

- **WHEN** `success.stdout` is longer than 1 KiB in UTF-8 bytes
- **THEN** the document fails as `config-invalid` naming the document, the target and `stdout`, because no run could ever carry that text in the last 1 KiB

#### Scenario: The evidence crosses the lease answer

- **WHEN** a lease resolves a target that declares `success`
- **THEN** the lend result carries the evidence beside the target's other members, so the command needs no document of its own

#### Scenario: A lease answer whose evidence cannot be enforced is refused

- **WHEN** the `channel.lend` answer carries `success` with neither `stdout` nor `stderr`, with a member that is empty or all ASCII whitespace, or with a member longer than the 1 KiB tail window
- **THEN** `hand download` fails as `ipc-unavailable` naming the target, runs no hook or programmer, and releases the lease exactly once

#### Scenario: An evidence member that is not a string is refused

- **WHEN** `success.stdout` is a number or boolean rather than a string
- **THEN** the document fails as `config-invalid` naming the document, the target and `stdout`

### Requirement: A target's success evidence is judged in the tail of the stream it names

A run SHALL count as a success only when the programmer exited `0` **and** every
declared stream carries its text in the last 1 KiB of that stream's captured
output, matched as a literal, case-sensitive byte substring. A declared stream
without its text SHALL fail as `device-provision-failed` naming target, stream,
text and status `0`, quoting each non-empty stream's kept last 2000 bytes, and run
no post-hook. Undeclared streams SHALL NOT be consulted, nor streams interchanged.

#### Scenario: The evidence is the programmer's last word

- **WHEN** the programmer exits `0` and its stdout ends with the declared `successfully!` inside the last 1 KiB
- **THEN** the download succeeds and reports the same eleven members as an unverified target

#### Scenario: A verdict buried under later output is not credited

- **WHEN** the programmer prints the declared text and then prints more than 1 KiB of further output before exiting `0`
- **THEN** the download fails as `device-provision-failed`, because the rule is what the programmer finished saying

#### Scenario: An exit `0` without the evidence fails

- **WHEN** the programmer exits `0` printing `No uart device connected: g_uart_conn_state = 0` while `stdout` evidence `successfully!` is declared
- **THEN** the download fails as `device-provision-failed` naming the target, `stdout`, the text sought and status `0`, quotes the programmer's output, and runs no post-hook

#### Scenario: The two streams are not interchangeable

- **WHEN** only `stdout` is declared and the programmer prints the text on stderr
- **THEN** the download fails as `device-provision-failed`

#### Scenario: A non-zero exit is never rescued by the evidence

- **WHEN** the programmer exits non-zero after printing the declared evidence
- **THEN** the download fails as `device-provision-failed` naming its status, because the evidence rule never masks a real failure

#### Scenario: Evidence matching is literal and case-sensitive

- **WHEN** `stdout` evidence `successfully!` is declared and the programmer prints `Successfully!` inside the last 1 KiB before exiting `0`
- **THEN** the download fails as `device-provision-failed`, because matching applies no pattern, case folding or line-ending normalization

