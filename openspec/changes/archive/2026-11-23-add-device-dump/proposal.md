# Add `hand device dump`

## Why

`hand device setup --from <FILE> --device <HW_ID>` is the only way a product plugin
package reaches a board, and nothing goes the other way. `/product/plugin.pkg` holds
the exact `plugin.json` bytes and the exact script bytes that were published, but
the host can only report the package's *layout* (`hand plugin info`); an operator
who lost the source tree, or who needs to see what a bench really runs, has no
command that turns the board's file back into the two files it came from.

The bytes are already reachable - `device.read` serves the whole file over the
session the daemon holds - and the format and document rules are already code.
What is missing is the mirror of `setup --from`: read the package, check it in
memory, and write `plugin.json` and the script unchanged into a local directory.

## What changes

- **`hand device dump --to <DIR> [--device <DEVICE>] [--force] [--json]`** reads
  `/product/plugin.pkg` from one board through the daemon, which it starts lazily
  when none answers, and writes the package's two sections unchanged: the manifest
  bytes to `<DIR>/plugin.json` and the script bytes to `<DIR>/<script>`, creating
  `<DIR>` and the script's subdirectories. It opens no port itself, sets no
  deadline of its own, writes nothing to the board and executes nothing.
- **Everything is decided before anything is written.** `--to` naming an existing
  non-directory is `config-invalid` before any daemon is asked. After the read,
  the package is checked by the structural reader `plugin info` uses, the manifest
  by every document rule the loader applies without a script on disk (one UTF-8
  JSON object, no repeated member at any depth, `version`, `model`, a relative
  `script`, the channel entries and the `download` block), the script section as
  UTF-8 text, and the declared `script` as a path that stays inside `<DIR>`. A
  refusal writes nothing and does not create `<DIR>`.
- **A package whose manifest names a script outside the document directory - the
  shared script `product-plugin` lets a document declare - is refused**, because
  the dump has nowhere to put it without writing outside `<DIR>`. This is a
  documented limit of the export, not a change to what a document may declare.
- **Nothing is overwritten without `--force`.** When `<DIR>/plugin.json` or the
  target script exists, the command fails as `config-invalid` naming the file and
  leaves it untouched; with `--force` both files are replaced. The script is
  written first and `plugin.json` last, so the manifest's presence means the dump
  completed; no temporary file is used.
- **The report is `{hw_id, path, directory, document, script, size}`** as one
  object with `--json`, or the same six facts as text, printed only after both
  files are written. Paths are absolute; `size` is the package's byte length.
- **The closure is byte-for-byte.** The manifest and the script are the package's
  own section bytes, never re-rendered, so the package `hand plugin check` builds
  from `<DIR>/plugin.json` equals the file the board holds.
- **`--device` follows `hand call`'s selector rule**: a configured alias or a
  16-digit `hw_id`, and absent it names the bench's only board; several boards
  and none are `channel-attribution-ambiguous` and `channel-not-found`. To resolve
  it where the configuration lives, **`device.read`'s parameters become
  `{device?, path}`** in place of `{hw_id, path}`, resolved by the daemon in the
  bench read the request already takes - the shape and the safety rule
  `device.run` established. `hand plugin info` sends its hardware ID as `device`
  and keeps its 16-hex parser; its failure kinds are unchanged. No method, answer
  member or error kind is added, and the protocol version stays 1.
- **Failures keep the existing kinds**: a board that stores no package is the
  daemon's `config-invalid` hinting `hand device setup`, a selector that names no
  single board keeps `channel-not-found` or `channel-attribution-ambiguous`, a
  board that cannot be read is `channel-offline`, and every package, document,
  path and write fault is `config-invalid` naming what it is about. stdout stays
  empty on every failure.

`crates/hand/src/skill.md`, `README.md` and `doc/design.md` describe the command
and add it to the lazily started set.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `device-management`: the `device dump` command - its arguments and pre-check,
  what it validates before writing, the path boundary, the overwrite rule, the
  byte-for-byte export and its report, its board selection and its failures.
- `ipc-protocol`: `device.read` takes `{device?, path}` with the selector rule
  `device.run` already has, refuses an unknown member, and keeps its answer.
- `skill-manual`: the lazily started set names `device dump`.

## Impact

- New: `crates/hand/src/dump.rs`, `crates/hand/tests/device_dump.rs`.
- Modified: `crates/contracts/src/device.rs` (`DeviceReadParams`),
  `crates/daemon/src/server.rs` (`device_read` resolves the selector through
  `Bench::select`; the hardware-ID-only hint retires), `crates/daemon/src/plugin.rs`
  (the document rules that need no script on disk become one function the loader
  and the dump share, with the loader's check order unchanged),
  `crates/daemon/tests/serve_control.rs`, `crates/hand/src/{cli,output,plugin_info,plugin_check,lib}.rs`,
  `crates/hand/src/skill.md`, `crates/hand/tests/{plugin_info,skill_manual}.rs`,
  `README.md`, `doc/design.md`.
- Untouched: `crates/control-link/**`, the board firmware and protocol, every
  channel method, the identity configuration directory (`devices/<HW_ID>.json` is
  neither read nor written), `plugin_package::inspect` (reused as is).
