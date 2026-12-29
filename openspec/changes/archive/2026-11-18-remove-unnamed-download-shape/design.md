# Design

## Context

See `proposal.md` - Why. Nothing is released (0.1.0, no tags), so this is a fresh design:
the unnamed shape is deleted, not deprecated. The starting point is the shape the previous
change left: `Download` holds `Vec<Target>` where a legacy block became one target with
`name: None`; `select_target` has a branch for a document whose only target is unnamed;
`DownloadResult.target` is `Option<String>`; the loader's `DownloadFile` carries the unnamed
shape's five fields beside `targets`, and `check_download` refuses their combination with
`targets`.

## Goals / Non-Goals

**Goals:**

- One document shape: `download.targets`, non-empty, every element named.
- One decode path, one selection path, one report type - no `Option` that exists only for
  the deleted shape.
- The same observable behavior for a document that already declares `targets`.

**Non-Goals:**

- Reading, converting or specially diagnosing a legacy block. No released document uses
  it, so its five member names are simply unknown members, ignored like `transport` or
  `erase`.
- Any deprecation period, dual-read window, migration hint or automatic rewrite.
- Renaming `--target`, changing its matching rule, or adding `--target all`.
- Any change to the package, the IPC methods, the board protocol or error kinds.

## Decisions

### D1: No special case for the old member names

The block object is read by member: only `targets` is looked up, and no second decode of
the block exists (the former `DownloadFile`/`PositionedDownload` machinery is deleted with
the shape it served). `channel`, `command`, `image`, `pre_download` and `post_download` at
the block's own level are never read, so they fall under the block's existing unknown-member
rule and are ignored - the same rule that already ignores `transport`. The only block-level
requirement is a non-empty `targets` array, so a block that declares only the old members
fails as "declares no `targets`", which is the truth about the fresh design.

Alternative considered: keep a keys check that refuses those five names with a migration
hint. That machinery exists only to serve documents that predate a release, and there are
none; it would also carve an exception into the uniform unknown-member rule for no reader.

### D2: An absent target name is a decode error, not an `Option`

`Target.name` becomes `String`. Each element is still decoded from its own `Value`, so a
missing `name`, a `null` and a number each keep a document-and-target message, and the
target is identified by its usable name when it has one and by its index otherwise. No
runtime code branches on `Option<String>` any more, and no report can produce `null`.

### D3: Selection has one path

`select_target` keeps: an exact, case-sensitive match for `--target`; with no flag, the
single target; with several, a `config-invalid` listing them; an unknown spelling is
`config-invalid` naming the option and the declared names. The unnamed-document branch
disappears with its message, and the ordering (selection before the image, channel and
lease) is unchanged.

### D4: The report member is a string

`DownloadResult.target` becomes `String` and the renderer writes it third, always. Text
mode keeps `-` for a skipped hook only; a target name is never `-` because every run has
one. The member count stays eleven.

### D5: Test fixtures wrap the old body instead of being rewritten one by one

The loader keeps a raw-block helper (`download_block_document`) for the cases that judge
the block itself, and adds `target_document`, wrapping the body it is given as one element
of `targets` under a fixed name (`main`) - the existing bodies already carry
`channel`/`command` and the optional members, so they become targets unchanged, and
assertions read `download.targets[0]`. The command's `bench` helper wraps its command the
same way so its call sites keep their arguments, and inline fixtures go through a
`one_target` helper; only cases that asserted a target-less report or the unnamed refusal
change. The behavior coverage therefore survives the shape change instead of being
rewritten around it.

### D6: Docs state the shape once

`doc/design.md`'s plugin paragraph states `targets` as required and drops the unnamed shape
and the exclusivity sentence; the `hand download` paragraph loses the "unnamed document
refuses `--target`" clause. `README.md`'s download bullet does the same. No migration note:
there is nothing to migrate from.

## Risks / Trade-offs

- **A block-level typo of a target member is silently ignored.** That is the document's
  uniform rule for unknown members, applied without exception; the fresh design trades the
  legacy-diagnosis machinery for that uniformity, and `hand plugin check` still refuses a
  block with no `targets`.
- **Fixture wrapping could hide a shape regression** if every test fed `targets` even where
  the old shape was the point. The loader keeps explicit tests for a block with no `targets`
  and for ignored block-level members, so the single shape is pinned rather than assumed.

## Migration Plan

None. Nothing is released; the change and the code land together and no compatibility
window exists. Rollback is a plain revert.
