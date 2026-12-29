# Proposal

## Why

A DUT is declared by a per-board JSON file, but nothing can create one: `channel set`
only edits files that exist, and every other field has to be typed by hand with no
validation. Worse, the values that describe the product — which script runs on the
board, which baud rate its console speaks — have no home at all, so each bench
re-types them and every new board starts from a guess.

That product knowledge belongs to the product, not to a bench. This change gives it a
document (`plugin.json`), gives the board a single installation verb
(`device setup`), and makes the three-source merge that follows (per-DUT override, product
default, built-in default) the documented way a channel setting is chosen.

## What Changes

- Adds `hand device setup --from <FILE> --device <HW_ID> [--json]`: validate the
  project-side DUT template, resolve the product plugin it references, precheck the
  whole configuration directory for conflicts, then atomically install
  `<hw_id>.json`. A failed run leaves the set of files in that directory unchanged. It needs neither a
  board nor a daemon.
- The project template loses `hw_id`: the board is a replaceable part, so its hardware
  serial stays out of the repository and arrives on the command line. The installed
  file is the template's document plus `hw_id`, with `plugin` rewritten to an absolute
  path.
- Introduces the product plugin document `plugin.json` (`version`, `model`, `script`,
  `channels`) as the author of product channel defaults. Every path inside it resolves
  relative to the document, and the referenced script must be self-contained because it
  is the only file that later travels to a board.
- `channel set` learns to write a channel alias (`--alias`) and to remove an override
  it can no longer express (`--unset <FIELD>`), through the same validate-then-write
  path it already uses.
- Channel configuration resolves each setting through three sources (per-DUT entry, plugin
  entry, built-in default), judges channel-alias uniqueness on the merged entry,
  and never lets an unreadable plugin block a command: it degrades to the per-DUT entry
  and warns.
- Drops the planned `hand plugin list` and `hand plugin load` verbs together with
  `doc/requirements.md`, which this change deletes. Provisioning a board now has exactly
  one writer, so board writes belong to `device setup` (next change), not to a second
  command family.

Out of scope, deferred to later changes: writing anything to the board and the
control-link methods that carry it, plugin execution, the `targets`, `images`, `tool`,
`log_rules` and `target_order` plugin members, an effective-setting provenance display
(`channel show`), and the `plugin`-subcommand replacement for iterative push.

## Capabilities

### New Capabilities

- `product-plugin`: the product plugin document — its members, how its referenced paths
  resolve, the self-containment rule for its script, and the contract that a broken
  plugin degrades rather than blocks.

### Modified Capabilities

- `device-management`: adds `hand device setup` and the two shapes it connects — a
  project template without `hw_id` and an installed per-board file that carries it.
- `channel-management`: product defaults join the configuration merge, alias uniqueness
  moves to the merged entry, `channel set` gains `--alias` and `--unset`, and plugins
  that cannot be read degrade with a warning.

## Impact

- `crates/hand/src/cli.rs`: new `device setup` subcommand, new `channel set` arguments,
  and their human/JSON rendering in `crates/hand/src/output.rs`.
- `crates/daemon/src/channel/config.rs`: resolve and merge plugin channel entries,
  post-merge alias uniqueness, and the alias/unset write path.
- New plugin document module (`crates/daemon/src/plugin.rs`) holding parsing,
  path resolution and the self-containment check; shared by `device setup` and the
  channel loader.
- `doc/design.md` §1.2 loses the retired `plugin.*` namespace, and §§2-3 gain the new
  `channel set` flags, the plugin as a field source and a `device setup` paragraph.
  `doc/requirements.md` is **deleted** by the Gate-2 ruling: `openspec/specs/` is the only
  source of truth, so its FR-PS-2 and FR-PS-3 text is dropped rather than revised, and
  `.git/info/exclude` loses its entry for it.
