# Add `hand plugin info`

## Why

The host can build a product plugin package and publish it, and it can say what
package a document *would* build (`hand plugin check`). It cannot say what is
actually on the board. After a provision the only answers available are "the
write and its read-back agreed" and, if something went wrong later, the operator's
memory of which document produced that file.

The bytes are already reachable: `fs.get` reads any published path, and the daemon
has held the board's control port since the control-link change. What is missing is
a command that asks for the file, checks that it is a version 1 package, and
reports the layout in the shape the check already uses - so an operator can
compare the board against the document without guessing and without a board-side
reader.

## What changes

- **`hand plugin info --device <HW_ID> [--json]`** reads `/product/plugin.pkg`
  from one board and reports its package layout. It reaches the board through the
  daemon, which it starts lazily when none answers; it opens no port itself and
  sets no deadline of its own, exactly as `device status` and `device provision`
  do.
- **One new daemon method, no board method.** `device.read {hw_id, path}` answers
  `{hw_id, path, data}` with the file's bytes as base64, served as one turn of
  that board's session whose single job is the `fs.get` blocks that cover the
  file. The board protocol is unchanged: version 0, the same four `fs.*` methods.
  An older daemon answers `unknown-method`.
- **The bytes are validated on the host, as structure only.** A reader beside the
  builder enforces the format rules the `product-plugin` spec already states -
  magic, version, header arithmetic, one manifest, one script, reserved type,
  ordering, alignment, zero padding, bounds - and returns the same `Layout` the
  builder returns. Nothing is decoded into a document, a model or a script, and
  the script is never interpreted or executed.
- **The report is the check's `package` object.** `hand plugin info` prints one
  object with `hw_id`, `path` and `package`, where `package` carries
  `total_bytes` and, per section, `type`, `name` (`manifest` or `script`) when the
  type has one, `offset` and `length` - the object `hand plugin check` prints,
  from the same type, so the two cannot drift.
- **Failures reuse the existing kinds.** A selector that names no enumerated board
  is `channel-not-found`; a board whose control port cannot be opened or whose
  exchange fails is `channel-offline`; a file that is absent or that breaks a
  format rule is `config-invalid` naming the path and the first broken rule.
  stdout stays empty on every failure, and the exit code follows
  `cli-conventions`. No kind is added and no board error kind crosses the wire.
- **A stale help text is corrected.** `device provision` and `device status`
  still describe themselves as reading the control link directly; the control-link
  change made that false. The two doc comments are corrected and no behaviour
  changes with them.

Nothing on the board is written, replaced or executed: the command reads one file
over the session the daemon already holds. The board-side read-only exposure, its
single slot, `store-full` and the shipped decoder stay with `hand-fw`.

## Impact

- New: `crates/hand/src/plugin_info.rs`, `crates/hand/tests/plugin_info.rs`.
- Modified: `crates/contracts/src/{device,lib}.rs` (the method name and its two
  shapes), `crates/daemon/src/{control,server}.rs` (a read turn on the session,
  the method's dispatch), `crates/daemon/src/plugin_package.rs` (the structural
  reader beside the builder), `crates/daemon/tests/serve_control.rs` and
  `crates/hand/tests/common/mod.rs` (stand-in answers for the new method),
  `crates/hand/src/{cli,output}.rs` (the subcommand and its rendering),
  `crates/hand/src/lib.rs` if the module list needs it, `doc/design.md` and
  `README.md`.
- Untouched: `crates/control-link/**` (`get_file` already exists), `hand-fw`, the
  board's MicroPython, every other change.
