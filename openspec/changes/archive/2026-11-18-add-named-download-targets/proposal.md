# Proposal

## Why

A bench flashes more than one object on a single board - a boot loader, an
application image, a radio core - and each object may need its own channel,
programmer argv, image and hooks. Today a `plugin.json` can describe exactly one
unnamed download, so products either fold every variant into one programmer
command or keep the variants outside the product document, and `hand download
--target` is a reserved flag that refuses every spelling.

## What Changes

- A plugin document's `download` block MAY declare named targets:
  `"targets": [ { "name": ..., "channel": ..., "command": ..., "image": ...,
  "pre_download": ..., "post_download": ... }, ... ]`. Each element is a
  complete block validated by the rules the single block uses today; nothing is
  inherited from the block's own top level.
- A target `name` SHALL be a non-empty string without ASCII whitespace, unique
  within the document. The array SHALL be non-empty.
- The two shapes are exclusive: a `download` block declares either the existing
  single unnamed download (`channel` + `command` and the optional members) or
  `targets`, never both. Mixing SHALL fail as `config-invalid`.
- **BREAKING** for documents that already carry a `targets` member: it was an
  ignored unknown member and now shapes the block. A document that carried a
  malformed `targets` array validated before and fails now.
- `hand download --target <TARGET>` SHALL select one declared target. With
  exactly one named target the flag MAY be omitted and that target is used; with
  several it is required. An unknown spelling and a missing choice among several
  SHALL fail as `config-invalid` listing the declared names, and `--target`
  against an unnamed document SHALL fail naming the option.
- `<IMAGE>` SHALL keep overriding the image of the selected target, and the
  target's hooks keep the existing declared/undeclared rules.
- The `--json` report SHALL gain a `target` member: the selected name, or `null`
  for an unnamed document.
- Out of scope, deliberately: a `default` marker, `--target all`, a target with
  several sequential steps, passing the target name to `pre_download` /
  `post_download`, and any new IPC method, board protocol method or error kind.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `product-plugin`: the `download` block gains named targets - the declaration
  shape and its validation - the `--target` selection rule replaces the reserved
  refusal, and the fixed `hand download` report gains the `target` member.

## Impact

- `crates/daemon/src/plugin.rs`: `Download` becomes a container of validated
  targets; `Target` carries today's five settings plus an optional name.
- `crates/hand/src/download.rs`: `refuse_target` is removed; target selection
  runs as a local precheck before the image; the selected target feeds the
  existing hook, channel and argv steps unchanged.
- `crates/hand/src/cli.rs`: the `--target` help and the flag's `target_arg`
  documentation change; no new argument.
- `crates/hand/src/output.rs`: one new report member in JSON and one new text
  line.
- Tests: plugin loader unit tests, `download` integration tests, `plugin check`
  and `device setup` regression tests, output unit tests.
- Docs: `doc/design.md` (plugin document and `hand download` sections) and
  `README.md`'s download bullet.
- No dependency, protocol, package-section or `hand-fw` change: a target is host
  orchestration data, so a package still carries one manifest and one script and
  no image or target data.
