# Proposal

## Why

The `download` block currently accepts two exclusive shapes: one unnamed download, and
`targets`. Only `targets` is wanted. The unnamed shape costs a second validation path, an
optional target name, a `null` member in the report, a "document declares no target" refusal
branch and a whole requirement about the two shapes being exclusive. Nothing is released
(workspace version 0.1.0, no tags, no published product document), so this is a fresh design,
not a migration: the unnamed shape simply stops existing, and no compatibility layer is
built for it.

## What Changes

- A `download` block SHALL declare `targets`, a non-empty array of complete targets. That is
  the only shape; every other block-level member is an unknown member, ignored by the
  block's existing rule.
- Every target SHALL have a `name`; the loader no longer represents an absent name. With
  exactly one target, `hand download` still selects it without `--target`.
- The report's `target` member SHALL always carry the selected name: no `null` case, no `-`
  in text mode.
- Requirements about the unnamed shape, the exclusivity of two shapes, and reporting a
  target-less run are removed.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `product-plugin`: `download` declares only `targets`; its member rules are stated for a
  target; selection and the report lose their unnamed cases.

## Impact

- `crates/daemon/src/plugin.rs`: no unnamed-shape decode, no optional target name, one
  shape's validation.
- `crates/hand/src/download.rs`: selection no longer branches on an unnamed document;
  `crates/hand/src/output.rs` renders a non-optional target.
- `crates/hand/src/cli.rs`: help text drops the unnamed case.
- Tests: the loader's and command's fixtures that use block-level members are rewritten as
  one named target; behavior tests stay otherwise unchanged.
- `doc/design.md` and `README.md`: the two-shape paragraph becomes one shape.
- No dependency, IPC method, board protocol method, error kind or package-section change.
