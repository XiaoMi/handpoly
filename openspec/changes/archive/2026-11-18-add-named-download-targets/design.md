# Design

## Context

See `proposal.md` - Why. The current shape matters for the approach:

- `crates/daemon/src/plugin.rs` decodes `download` with a derived `DownloadFile`
  whose `channel: String` and `command: Vec<String>` are required by serde, then
  validates each member and returns one `Download` with the five public fields the
  command reads. That requiredness is why a `targets`-only block cannot decode
  today.
- `crates/hand/src/download.rs` runs `refuse_target` before it resolves the
  configuration directory, then reads the document, the block, the image, the
  hooks and the channel from `block.*` directly.
- `crates/hand/src/output.rs` renders the ten-member report; `DownloadResult`
  carries no target.
- `doc/design.md` §2 and §`hand download` and `README.md` state the reservation
  and must move with the code.

## Goals / Non-Goals

**Goals:**

- One document describes any number of named downloads, each a complete set of
  settings, with the same per-member rules the unnamed block already has.
- Existing single-download documents validate exactly as before.
- Target selection is a local decision: it needs the configuration and the
  document, nothing else, and it happens before the image, the channel and any
  lease.
- The host's error-kind, IPC-method and board-protocol inventories are unchanged.

**Non-Goals:**

- A `default` marker, `--target all`, or running targets in sequence.
- A target with several steps: one target remains one programmer invocation.
- Passing the target name to `pre_download` / `post_download`; `device.run`
  carries no arguments and this change adds no method.
- Per-target channel settings beyond the block's own `channel`: `baud_rate` stays
  the bench's merge of the DUT file, the document's entry and the default.

## Decisions

### D1: `targets` is an array of complete blocks

Each element carries `name`, `channel`, `command` and optionally `image`,
`pre_download`, `post_download`. Nothing is inherited from the block's top level.

Alternatives considered: a name-to-overrides object (merging rules have to be
explained per member and a typo silently loses a setting); a name-to-complete-block
map (would work, but the array is what the product documents are expected to look
like, and declaration order is free to report). With complete blocks, the resolved
download is exactly what the file says: no merge step exists to get wrong, and the
selection reports the name it used.

### D2: The two shapes are exclusive, and every unnamed member refuses `targets`

A block contains either `targets` or the unnamed shape's members. `targets` beside
`channel`, `command`, `image`, `pre_download` or `post_download` fails as
`config-invalid` naming the document and both members.

Only members this version does not know stay ignored. Silently ignoring a declared
`image` beside `targets` would be the exact mistake the operator needs told about:
the array declares the downloads, so nothing can inherit the value, and a run would
fail later with "no image" instead of "this member does not belong here".

### D3: The loader always answers targets; a legacy document yields one unnamed target

`Download` becomes a list of `Target`, and `Target` is today's five fields plus
`name: Option<String>`; a legacy block becomes one target with `name: None`. The
command therefore runs one code path and the "one unnamed download" invariant is
established once, in the loader, instead of being branched on again in the command.

An enum (`Unnamed(Target) | Named(Vec<Target>)`) was considered and rejected: every
consumer would match on it to reach the same fields, and the loader's own check
already guarantees an unnamed block yields exactly one element.

### D4: Decode loosely, then judge the shape explicitly

`DownloadFile`'s fields become optional and it gains `targets`, kept as the value
that was read (`Present`, the block's existing wrapper) rather than a derived
`Vec<TargetFile>`, so serde no longer decides which members are required and the
loader can judge each element itself; `TargetFile` decodes one element from that
value. The loader then enforces, in this order: the block is an object; it is not
both shapes; the unnamed shape requires `channel` and `command`; the named shape
requires a non-empty array. Every refusal names the document and, for a target, that
target's name when it has one and its index otherwise.

This keeps the good messages. With required serde fields, a `targets`-only block
would fail as "missing field `channel`" - true of the old shape, useless to the
author of the new one. A wrong-typed member of the unnamed shape keeps the existing
positioned re-read (`PositionedDownload`) and carries a line and column. A `download`
that is not an object and a `targets` of the wrong type are refused by name without a
position, and a wrong-typed member inside one element is decoded from the value tree,
so it is reported by that target's name or index, also without a position: the target
identity is what the author needs there.

Per-member validation is factored into the functions that already exist
(`check_download_channel`, `check_download_command`, `check_download_image`,
`check_download_hook`) and called once per target, so the two shapes cannot drift.

### D5: The target name follows `model`'s rule

A name is a non-empty string without ASCII whitespace, unique among the block's
targets, matched exactly and case-sensitively. It never reaches a shell or an argv:
it appears only in messages and in the report. The stricter alias rule (reserved
spellings, loader acceptance) exists because an alias names a port; a target name
names a row of the document, so the model's rule is the right weight. The two are
separate namespaces: a target may be named `probe` while a channel entry declares
that alias, and nothing binds the two.

Duplicate detection is a linear scan over the parsed names, before any per-member
validation, so a repeated name is reported once as a name problem rather than as two
valid targets.

### D6: Selection lives in `hand download`, not in the loader

The loader validates the document and answers its targets; the command chooses one,
because the choice depends on the `--target` flag and its failure is a CLI answer
with a hint. Keeping it in `crates/hand/src/download.rs` keeps `plugin.rs` a
validator that `device setup`, `plugin check` and `call` all share unchanged.

The command resolves the target after the document and its block load and before
the image. The order becomes: DUT selection, document and block, target selection,
image, hooks, channel and baud rate, `channel.list`, lease, pre-hook, child,
post-hook, release, report. Each refused choice is `config-invalid`, the kind every
other local fault uses, naming `--target` and listing the declared names in
declaration order - the unnamed-document refusal names the option alone, because
there are no names to list; no kind is added. The message shape follows the existing
candidate-naming failures. Each hint names the move that applies: `--target` for a
missing choice, exact spelling (case included) for an unknown one, and omitting the
flag for an unnamed document.

### D7: The report gains `target` third

`DownloadResult.target: Option<String>` and the JSON object order becomes `dut`,
`hw_id`, `target`, `channel`, `port`, `image`, `pre_download`, `post_download`,
`exit_code`, `stdout`, `stderr` - the identity of the run, then its settings, then
its outcome. Text prints `target: <name>` or `target: -`, the same `-` an omitted
hook uses, so one convention covers both "not named" answers. A named target is
always reported, including when it was the only one and the flag was omitted, so a
script never has to guess which target a run used.

### D8: Hooks stay target-agnostic

`device.run` carries a device and a function name; this change adds no argument
channel. A product that needs different hook behaviour per target declares different
hook names per target, or branches inside one hook on its own configuration. Adding
an argument to `device.run` would touch the control protocol for a need the array
shape already covers, and it stays a separate change.

## Risks / Trade-offs

- **A document that carried a malformed `targets` member validated before and fails now.** Mitigation: `hand plugin check` and `device setup` fail before anything is
  published, every message names the document and the offending member, and
  `README.md`/`doc/design.md` record the new shape.
- **`--target` callers see a new success path.** Previously every `--target` failed;
  now a matching one runs. Callers that pass `--target` against an unnamed document
  still fail with the same kind, so no caller silently changes meaning.
- **Error precedence moves.** An unknown target is reported before a missing image,
  because the image is the target's. The spec's scenario pins this; the integration
  test asserts no lease is sent.
- **`targets` beside a top-level `image` is refused rather than merged.** An author
  migrating from one block may expect inheritance. Mitigation: the refusal names
  both members, and the hint states that a target carries its own settings.
- **The package keeps its section types, not its bytes or offsets.** A document that
  adopts `targets` has different `plugin.json` bytes, so its manifest length and the
  script's offset change by definition. What must stay put is the set of section
  types: one manifest, one script, no image section and no target section. A
  regression test compares those types for a one-target document and the equivalent
  legacy document.
- **Rollback is not symmetric.** A host that predates this change reads `targets`
  as an unknown member and then fails the block's required `channel`/`command`.
  Rolling back therefore needs the document restored to the unnamed shape as well.
