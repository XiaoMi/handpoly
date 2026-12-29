# Design

## Context

- A DUT is declared by one JSON file in `${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`. Two projections read those files today: `identity.rs` takes only `alias` and `hw_id` for `device.list`, and `channel/config.rs` takes `channels[]` for the channel loader. Both ignore unknown members, which is why `plugin` can be added without a format migration.
- `channel set` is the only writer of that directory. It edits named fields of an existing file, never creates one, takes no lock and is deliberately non-atomic: its other members must survive, so it renders a document back over the original.
- A "plugin" is a `plugin.json` document plus the script it references. Nothing in the tree reads a plugin today, and the planned `hand plugin list` / `hand plugin load` verbs are dropped here rather than built.
- The board has no storage contract yet. `doc/hardware.md` notes the MCU's internal flash is shared with firmware, so what a board stores has to stay small.

## Goals / Non-Goals

**Goals:**

- One host-side verb installs a binding, so a board is onboarded by a command rather than by hand-editing JSON.
- Product knowledge (model, script, channel defaults) has exactly one author, and a bench stops re-typing it.
- The merge that produces an effective channel setting is total and documented: DUT entry, plugin entry, built-in default.
- Record the board-side rulings this change defers, so the next change inherits decisions instead of re-arguing them.

**Non-Goals:**

- Any write to a board, any control-link method, any `hand-fw` change. Nothing here needs a board present.
- Plugin execution, and the plugin members that describe targets, images, tool, log rules and target order: parsed as unknown members today.
- An effective-value provenance display. `channel ls` reports `dut`, `channel`, `alias`, `transport` and `state` only; showing where a baud rate came from needs a surface of its own.
- A per-invocation channel override, such as a `--baud` flag on a read. Resolution has three sources; a flag above them would be a new command surface, not a loader change.

## Decisions

### Product knowledge lives in the plugin, not in the DUT file

`plugin.json` owns `model`, `script` and the product's `channels` defaults. The DUT file owns the binding (`alias`, `hw_id`, `plugin`) plus per-bench channel overrides. Eight boards of one product would otherwise repeat the same product facts eight times, and a product change would be eight edits.

Alternative considered: keep the model in the DUT file and let the plugin carry only the script. Rejected because the model is what a caller reads to know which product it is about to flash, and two sources for it invite disagreement.

### The template carries no `hw_id`

`hand device setup --from <FILE> --device <HW_ID>` splits the document: the template is a repository artifact describing a bench slot and a product, and the hardware ID arrives on the command line. A board is a replaceable part; its USB serial is not project content, and an RMA replacement must not be a repository edit.

Alternative considered: keep `hw_id` in the template. Rejected on the above, and because it makes the repository bench-specific: a fresh clone would carry serials that mean nothing on another bench.

Consequence worth stating: installing one template onto two boards is refused by the alias-uniqueness rule. That is the intended behaviour — an alias is a name a person assigned to a board, so two boards sharing one template need two templates (`lock-1`, `lock-2`).

### The installed document is the template plus two rewritten values

Setup writes the template's members in their original order, adds `hw_id`, and rewrites `plugin` to an absolute path. Absolute, because the config directory is per-machine state: a relative path there would resolve against a project root the file no longer sits next to. Relocating the repository therefore requires re-running setup, which is a visible, cheap failure (`config-invalid` naming the plugin) rather than a silent misresolution.

Alternative considered: store the repository root once and resolve all plugin paths against it. Rejected as a second fact to keep in sync for no additional capability.

### Install is atomic; `channel set` stays non-atomic

Setup creates the configuration directory when it is absent, validates the template, resolves the plugin, prechecks the whole directory, then writes a temporary file beside the target and renames it. Every failure the process survives (validation, resolution, write error) leaves the set of files in that directory unchanged. A kill or power loss can leave the temporary file behind; its name does not end in `.json`, so the loaders never parse it, and a run that reaches the write replaces it under the same name, so the target path itself is never partial. `hw_id` is inserted immediately after `alias` so the rendered document reads in the order a person would write it.

This does not contradict `channel set`: setup produces a whole document from a source of truth and can be re-run, so a partial file would be pure damage; `set` edits a file whose value must be preserved, and its documented "may end up empty" behaviour already tells the caller to repair or re-run. Adding atomicity to `set` would change a documented contract for no part of this proposal.

One narrowing landed on `set` instead: an update that leaves the parsed document unchanged is not written at all, so a no-op `--unset` on a hand-formatted file keeps its bytes and a write always means the document moved. A skipped write also takes no stamp comparison, so it reports no changed-on-disk warning; there is nothing left to clobber, and the warning's contract is phrased around a write.

### Conflicts are refused rather than resolved

Only one conflict exists: the template's alias already belongs to a different hardware ID. Setup fails naming both files and hints that the other file is removed when a board is replaced. No `--replace`, no `--force`. A same-`hw_id` file is not a conflict — the path is derived from the hardware ID, so rewriting it is the normal update path.

Alternative considered: a `--replace` flag that deletes the conflicting binding and prints it. Rejected for now: silent rebinding is how the wrong product gets flashed, and `rm` plus a re-run is explicit, self-documenting and rare (board replacement only).

### Three-source merge, judged after merging

A channel takes each field from the first source that names it: the DUT file's entry, the plugin's entry for that channel, then the built-in default. Uniqueness and the reserved `serial:<digits>` spelling are judged on the merged entry, because a plugin alias and a file alias can collide even though each document is internally consistent. Only the merged alias resolves; an alias shadowed by an override stops resolving, which is the honest reading of "this bench renamed the channel".

Alternatives considered: two layers (no plugin `channels`), rejected because baud rate is a product property — every bench of a product would re-type it and a wrong value would silently produce garbage. The same three sources with the plugin above the DUT file, rejected because the point of an override is that the bench knows its own adapter.

### Plugin failure: fatal at install, degrading at load

`device setup` refuses a template whose plugin is missing, malformed, or whose script is not self-contained. The loader does the opposite: a plugin it cannot read is treated as absent, the DUT keeps the entries its own file declares and falls back to built-in defaults, and one warning names the plugin. The repository moving out from under an installed file must not stop `channel ls`, `read`, `attach` or `send`.

### The script is self-contained

The `script` member is the single file that later travels to a board, so an import resolved from a sibling `.py` would work on the host and fail there. The check lives in the plugin loader, so every consumer inherits it: setup treats the failure as fatal, while the channel loader degrades to the DUT's own entries with one warning. A sibling import therefore costs the product's channel defaults until a person fixes the script, which is a visible failure rather than a board-side surprise. The check is heuristic (it names imports, it does not execute them), which is acceptable: a miss surfaces as a board-side failure that the next change reports loudly.

Paths inside the plugin resolve relative to `plugin.json`, never to the working directory or the referencing DUT file, so a plugin can be edited from anywhere and still be read the same way.

### Numbered aliases are a convention, not a field

`lock-1`, `lock-2` are plain aliases. No index member, no automatic numbering: a number assigned by the installer would depend on what this machine has installed, so two machines would disagree and the board's copy would keep changing. Nothing in the schema or the uniqueness rules changes.

The trigger for promoting the convention to a field is recorded: if a product is literally named `lock-2` while another bench uses a `lock` family index 2, family interpretation by string becomes ambiguous, and that is the moment to add `index`, display `alias-index`, and let `--dut <alias>` name a family explicitly.

### Deferred board rulings

Recorded here so the next change starts from decisions, not from scratch:

- The board holds an opaque projection only: the bytes of `plugin.json`, the bytes of its script, the two SHA-256 digests, and a separate alias string. It never holds the DUT file, its channel overrides, or the absolute plugin path.
- Firmware stores and returns bytes; it never parses them and never compares digests. The host computes the digests at install and compares them at read, so the board cannot be the judge of its own contents.
- The alias is stored as its own segment, outside the hashed bytes: it is a per-board binding, while the plugin bytes are per-product. Putting it inside would make two boards of one product disagree with the product's own file and make the digest stop answering "is this the version I installed".
- `channel set` never touches the board. The two writers are disjoint by field: setup owns the binding and the plugin, `channel set` owns `channels[]`. No synchronisation requirement can arise.
- Recovery from a bad board write is re-running setup, not a state machine: no generation counters, no double buffering, no drift detection. Only a fixed size limit is needed, with one `blob-too-large` error.
- The board is never an author. No `device setup --from-board`: reverse-generating a binding from a board would have to answer which alias wins and which plugin path a fresh machine should record, and neither is answerable without a person.
- Plugins are found on the machine today. Reading a plugin's defaults off a board (so a fresh laptop can attach a console without the repository) belongs to the change that adds the board projection.
- The board-side write verb is `device setup --push` (or `device provision`), never a `hand plugin load`. The `plugin` subcommand family is retired: it would be a second writer of board contents and its `list` duplicates `device list`.

## Risks / Trade-offs

- [Installed files drift from their template, and nothing detects it] → Setup is idempotent and can be re-run; drift stays a visible state rather than being auto-repaired, because auto-repair would need a background writer. A `--check` comparison is the natural next addition.
- [Post-merge alias collisions can be introduced by editing either document] → The loader already fails the snapshot as `config-invalid` and keeps the last valid one with one warning, so a bad edit degrades instead of misresolving.
- [An absolute `plugin` path breaks when the repository moves] → Fails loudly as `config-invalid` naming the plugin, and degrades to built-in defaults for running commands; the fix is one `device setup` run.
- [Self-containment detection is heuristic] → False negatives surface on the board after the projection change; the rule is stated as "imports resolvable from a file in the script's own directory" so the check can tighten without a spec change.
- [`--unset` can silently revert a field to a built-in default when the plugin does not declare it] → Documented as the merge rule's third source; the exit status still reports the write so a caller can compare the file.
- [Two DUTs normally share one plugin, so a plugin edit changes several boards at once] → Intended: product facts are shared. Alias scope stays per DUT, so nothing cross-DUT is validated beyond what exists today.

## Migration Plan

No migration: nothing released reads these documents yet. Files written by hand, including the two-member `{ alias, hw_id }` form, stay valid because `plugin` is optional to the loader and unknown members are ignored.
