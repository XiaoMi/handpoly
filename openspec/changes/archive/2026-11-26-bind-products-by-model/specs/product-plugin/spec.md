# Spec Delta

## MODIFIED Requirements

### Requirement: Carried members are reported, not interpreted

`version` MAY carry a non-empty string; it names something a person reads - the product
revision - and no behaviour depends on it. `model` SHALL carry a non-empty string without
ASCII whitespace; it names the product family and is the key that pairs a local
`.hand/plugin.json` with a board: a local document whose `model` equals the published
package's `model` is that board's document, and one whose `model` differs is refused. No
other behaviour depends on either value. `channels` MAY carry an array of the channel entries
`channel-management` defines, one per canonical channel at most.

#### Scenario: Version is carried but not interpreted

- **WHEN** a plugin document declares `version` `0.1.0`
- **THEN** it validates, and no behaviour depends on the value beyond reporting it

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

#### Scenario: Unknown member is ignored

- **WHEN** a plugin document carries a member the loader does not implement, such as `targets`
- **THEN** the document still validates and that member has no effect

#### Scenario: Unknown member inside a channel entry is ignored

- **WHEN** a `channels` entry carries a member the loader does not implement, such as `rts`
- **THEN** the document still validates and that member has no effect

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

### Requirement: A board is warmed when the daemon identifies it

The daemon SHALL warm a board unprompted, once per session for this trigger, at the first
enumeration that reports its control and MicroPython REPL ports. The periodic sweep and
`device.status` SHALL count; `device.run`, `device.provision`, `device.read` and
`device.list` SHALL NOT. Its script SHALL be the cached package's script section, because a
warm-up has no requesting command to take a working directory from; a request whose local
document differs SHALL deliver that document's script under the delivery rule. A session a
call already used counts as warmed.

#### Scenario: A board that appears is warmed

- **WHEN** an enumeration reports a board's control and REPL ports for the first time in a session, and the cached package holds a script
- **THEN** that script is delivered without a call, and the session holds its digest

#### Scenario: The sweep warms without a request

- **WHEN** the board enumerates and no client asks for anything
- **THEN** the periodic sweep warms it, and the first call that follows reports `injected: false`

#### Scenario: A board with no REPL interface is not warmed

- **WHEN** the board enumerates its control port and no interface 0
- **THEN** no script warm-up is enqueued; the independent cache fill still reads the package
  once over its control port, so listing can report its published model

#### Scenario: No script is nothing to warm

- **WHEN** the cached package holds no script section or failed validation
- **THEN** the warm-up ends without a delivery and without a failure

#### Scenario: A mismatching model changes no warm-up

- **WHEN** a board is warmed from its package and a later request comes from a directory whose `.hand/plugin.json`
  declares a `model` the package does not
- **THEN** the warm-up's delivery stands, and that request fails as `config-invalid` naming both models

#### Scenario: A warm-up runs once per session

- **WHEN** a later sweep or request enumerates an already warmed board
- **THEN** no second warm-up is enqueued for that session by this trigger

#### Scenario: A call before a sweep warms nothing

- **WHEN** a call delivers the script and a sweep later enumerates that board
- **THEN** no warm-up is enqueued, so the digest the call recorded is not delivered over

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
document. The chosen path SHALL be made absolute, and SHALL exist, be a regular file and be
readable; any other answer SHALL fail as `config-invalid` naming that path. Image validation
SHALL occur after the resolved lend result and before any download hook or programmer.
Every failure after a lease was acquired SHALL release it exactly once, preserving the
image failure's kind even if release also fails.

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

### Requirement: hand call calls one function a board's script defines

`hand call <FUNCTION> [--device <DEVICE>] [--json]` SHALL call the selected board's resolved
script through the daemon's MicroPython REPL session, starting a daemon when needed.
`DEVICE` SHALL select an enumerated 16-digit `hw_id`, never a model or host alias; without
it the bench's only board SHALL be selected. The CLI SHALL carry its absolute `cwd` in
`device.run`, open no serial port, impose no deadline of its own and add no board method or
error kind.

#### Scenario: A run reaches the board through the daemon

- **WHEN** `hand call step --device 05B8FFD649769855` runs while no daemon answers
- **THEN** it starts a daemon, sends one `device.run` with the requesting cwd and opens no CLI serial port

#### Scenario: A bad spelling fails before any endpoint

- **WHEN** `--device` is an empty string
- **THEN** the argument parser rejects it before daemon startup or a port is opened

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

### Requirement: The board copy is a section of the published package

When board fallback is used, the script SHALL be the script section of the valid package
cached from `/product/plugin.pkg`, located with the structural package reader. A call
SHALL perform no package control read of its own. An absent/invalid package or one with no
script section SHALL fail as `config-invalid` naming the package and hinting `hand device setup`.

#### Scenario: The section is executed, not the whole file

- **WHEN** the cached package's script section is at offset 152 with length 87 and no matching digest is held
- **THEN** exactly those 87 bytes are sent to the REPL, never the manifest or whole package

#### Scenario: Nothing is published

- **WHEN** the board publishes no package and the local document is absent
- **THEN** the call fails as `config-invalid` naming `/product/plugin.pkg` and hinting setup

### Requirement: `hand download` renders the document's download block

`hand download [<IMAGE>] [--device <DEVICE>] [--target <TARGET>] [--json]` SHALL ask
`channel.lend` to select the board and resolve its product document/target using the
requesting cwd, with IPC `channels` omitted for automatic download mode. After the lend
result the CLI SHALL validate the host image, render argv and run hooks/programmer under
one board download lease with optional UART borrowing. It SHALL retain the eleven report
members; channel/port SHALL be null for a no-UART target. It SHALL
read no local product document itself and add no IPC method, board method or error kind.

#### Scenario: A product with a download block is flashed

- **WHEN** the resolved document declares a usable download target, the image is valid and its programmer can run
- **THEN** the command renders that target's argv, runs it and reports `exit_code` `0`

#### Scenario: A failure keeps an existing kind

- **WHEN** any step fails
- **THEN** the command reports an existing kind, prints no success object and exits nonzero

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

### Requirement: The download block declares targets

`download` SHALL declare `targets`, a non-empty array of objects. Each element SHALL carry
`name` and `command` and MAY carry `channel`, `image`, `pre_download` and `post_download`,
each judged by its member's rule. Absent target `channel` SHALL mean no HAND UART.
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

### Requirement: The download channel names a canonical channel or an alias this document declares

A target's `channel` SHALL be optional; omission SHALL mean no HAND UART. When present it
SHALL be a string naming `serial:0` through `serial:3` or one accepted alias declared by
exactly one entry of this document's `channels`. Any other value or repeated/refused alias
SHALL fail as `config-invalid` naming the document and value. Top-level channel entries
SHALL NOT imply a target UART when its channel is absent.

#### Scenario: The channel is canonical

- **WHEN** a target's channel is `serial:2`
- **THEN** it validates whether or not this document's entries include serial:2

#### Scenario: The channel is an alias this document declares

- **WHEN** this document declares alias `probe` on one channel and the target names `probe`
- **THEN** it validates and names that entry's canonical channel

#### Scenario: The name is neither

- **WHEN** a target names `probe` and this document declares no such alias
- **THEN** it fails as `config-invalid` naming the document and `probe`

#### Scenario: The channel is not a usable alias

- **WHEN** channel is empty, whitespace, `serial:7`, null or another non-string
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

### Requirement: The download command is an argv template

A target's `command` SHALL be a required non-empty string array. Its first element SHALL
be neither empty nor all ASCII whitespace; later elements MAY be empty. `{port}`,
`{baud_rate}` and `{image}` MAY repeat anywhere; `{tool_dir}` MAY occur only after the first
element. Unpaired braces, unknown placeholders, first-element `{tool_dir}`, or port/baud
placeholders on a no-UART target SHALL fail as `config-invalid` naming document/target
and refused placeholder. Later rendered arguments SHALL remain verbatim.

#### Scenario: A valid command template

- **WHEN** a UART target commands `["esptool.py", "--port", "{port}", "write_flash", "0x0", "{image}"]`
- **THEN** the document validates and retains the argv template

#### Scenario: The command is empty

- **WHEN** command is absent, empty, or starts with an empty/all-ASCII-whitespace string
- **THEN** it fails as `config-invalid` naming the document

#### Scenario: An element after the first is empty

- **WHEN** command is `["prog", ""]`
- **THEN** it validates because an empty argument is legitimate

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

### Requirement: A download holds one lease across its hooks and its programmer

The command SHALL hold one board download lease with holder `download` and selected
`hw_id`, optionally borrowing the target's UART. It SHALL render argv from settled facts,
resolve the executable once, derive referenced tool resources from it and run with no shell
or splitting. Pre-hook SHALL precede tool lookup/child; post-hook SHALL follow a successful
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

#### Scenario: Tool resolution fails inside the lease

- **WHEN** the pre-hook succeeded or was skipped and executable resolution fails
- **THEN** config-invalid wins, no child/post-hook runs and release occurs exactly once, even if release fails

#### Scenario: The pre-hook precedes discovery even with a resource placeholder

- **WHEN** command uses tool_dir, tool discovery would fail and the pre-hook fails first
- **THEN** the hook failure wins; discovery/child/post-hook are not reached and release occurs exactly once

#### Scenario: Directory derivation fails inside the lease

- **WHEN** pre-hook succeeded or was skipped and the selected resource-using executable has no nonempty parent
- **THEN** config-invalid wins, child/post-hook do not run and release occurs exactly once

#### Scenario: A selected resource-using tool cannot start

- **WHEN** the selected executable cannot start and command uses tool_dir
- **THEN** config-invalid names requested program, selected path and reason, tries no alternative, skips post-hook and releases exactly once

#### Scenario: SWD retains power hooks and ownership

- **WHEN** a no-UART target uses power_on, probe-rs over SWD and power_off
- **THEN** those steps retain their order and one board lease, with no UART closure or target UART communication

### Requirement: A download reports eleven members

JSON SHALL report in order dut, hw_id, target, channel, port, image, pre_download,
post_download, exit_code, stdout and stderr. All are strings except nullable hooks,
nullable channel/port and integer exit_code; captured bodies SHALL decode lossily as UTF-8.
UART downloads SHALL report string channel/port; no-UART downloads SHALL report null.
Text SHALL report the same facts as name/value lines, using `-` for absent fields and
omitting captured bodies. Nothing SHALL print before the last step succeeds.

#### Scenario: Both modes report the same facts

- **WHEN** success is repeated in text and JSON
- **THEN** both report the same DUT, hardware ID, target, channel, port, image, hooks and exit_code

#### Scenario: A skipped hook is absent in both modes

- **WHEN** the selected target declares neither hook
- **THEN** JSON carries null and text carries `-` for both

#### Scenario: A named target reaches the report

- **WHEN** target app succeeds
- **THEN** target is the third member/line and names app

#### Scenario: A failure prints no partial object

- **WHEN** any step fails after image settlement
- **THEN** stdout stays empty

#### Scenario: A no-UART report preserves its shape

- **WHEN** a no-UART target succeeds
- **THEN** JSON retains eleven members with channel/port null, and text uses `channel: -` and `port: -`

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

## ADDED Requirements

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

## REMOVED Requirements

### Requirement: An undeclared hook follows the script's convention

**Reason**: Shared-script naming conventions couple unrelated targets and hide download
side effects; each target must explicitly declare the functions it runs.
**Migration**: Declare pre_download and post_download on each target that needs them.
Omitted hooks are skipped; no compatibility scan or automatic inference remains.
