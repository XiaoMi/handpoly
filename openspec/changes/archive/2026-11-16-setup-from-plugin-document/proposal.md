# Proposal — setup-from-plugin-document

## Why

`hand device setup` installs a binding through a wrapper file a project has to hand-write: a
template JSON declaring `alias`, `plugin` and optional `channels`. It exists only to name the
product document and to restate what the product already declares, so every bench carries a
second artifact that drifts from `plugin.json` - a stale `channels` copy, an alias that no
longer matches the product's `model`, a template that resolves a plugin the product moved. The
product document is already the single authority for the script, the channel defaults and the
download block; a binding needs three facts (the alias, the board, the document) and a file to
hold them.

## What changes

- `hand device setup --from <FILE> --device <HW_ID> [--alias <ALIAS>] [--json]`. `--from` is the
  product document `plugin.json`; `--device` is unchanged (16 uppercase hex digits, rejected by
  the parser); `--alias` is optional and defaults to the document's `model`.
- The host precheck becomes: hardware ID shape, then an explicit `--alias` against the same
  alias rule as any binding (non-empty, no ASCII whitespace), then the document at `--from`
  through `Plugin::load` - which validates the document, its script, its channel defaults and
  its download block - and `plugin_package::build`. An explicit `--alias` is refused as
  `config-invalid` naming the value and the flag, without naming a file, because no file holds
  it, and before any daemon request or board access; the hardware ID is refused earlier, by the
  argument parser.
- The final alias is `--alias` when given, else `plugin.model()`. A `model` is already
  non-empty and whitespace-free by the loader, so the default cannot fail the alias rule.
- The installed `<HW_ID>.json` holds exactly `alias`, `hw_id` and `plugin`, in that order, with
  `plugin` the canonicalized absolute path of `--from`. It copies no `channels` and no other
  product member: the loader already merges the product document's `channels` as per-channel
  defaults under whatever the binding declares, so a bench override written later by
  `hand channel set` still wins, and a stale copy can no longer disagree with the product.
- `resolve_template` and `ResolvedTemplate` are deleted; there is no compatibility shim and no
  detection of the retired shape. A wrapper handed to `--from` fails through the loader's own
  rules as `config-invalid` naming that document.
- Unchanged: precheck, then one `device.provision` over the board's control session with the
  read-back comparison, then the atomic local write - and every fault kind for each step. The
  alias-conflict precheck keeps its three cases (another `hw_id` claims it: refused, both files
  named; the same `hw_id`: replaced; a broken sibling: skipped). `device setup` output keeps
  its five members in both modes, with `dut` the final alias.
- No new IPC method, error kind, firmware, package-format or download-path change.

## Impact

- `crates/daemon/src/channel/config.rs`: the template layer goes, `prepare` takes the document
  and an optional alias, and the installed document is built from the three facts.
- `crates/hand/src/setup.rs` and `crates/hand/src/cli.rs`: the new flag, its parsing and help,
  and the result's `dut`.
- `crates/daemon/src/channel/manager.rs`: one test installs a binding through `config::prepare`, so
  it moves to the plugin document and writes its bench override with `config::set`.
- `README.md`, `doc/design.md` and the CLI help describe the one-artifact flow.
- `crates/hand/tests/device_setup.rs`, `crates/hand/tests/channel_commands.rs`,
  `crates/hand/tests/cli_shape.rs` and the in-file tests of `config.rs` and `setup.rs` follow,
  including the default alias, an explicit alias, both invalid-alias shapes, the alias conflict,
  the update path and the wrapper refusal, plus the manager's plugin-loss case.
