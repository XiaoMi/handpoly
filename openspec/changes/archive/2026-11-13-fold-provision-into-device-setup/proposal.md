# Change: fold package publishing into `device setup`

## Why

Binding a board and publishing its product plugin are one act performed by one person in one
sitting, yet the CLI splits them into two commands with two template arguments and two failure
dialects. The split forces an order the tool does not enforce: `device provision` succeeds while the
host still names the old plugin, and `device setup` succeeds while the board still runs the old
package. Neither command alone leaves the bench consistent, so the pair must be run, and each
failure has to be read against the other command's state.

One command should do the whole act in the order that cannot leave a half-installed bench: decide
everything the host can decide, publish and confirm the bytes on the board, and only then record the
binding that names them.

## What Changes

- **`hand device setup --from <FILE> --device <HW_ID> [--json]` publishes as it installs.** It runs
  the whole host precheck first - hardware ID, template, product plugin, package build, alias
  conflict, rendered document - and stops with the configuration directory and the board untouched
  when any of them fails. Then it hands the built package to the daemon in one `device.provision`
  request, which writes it to `/product/plugin.pkg`, reads the same bytes back and compares them
  inside that one turn, and only after the daemon answers that they agree does the command write
  `<HW_ID>.json` atomically.
- **`hand device provision` is removed.** No alias, no deprecation shim, no `--offline` escape
  hatch: `device setup` keeps requiring a daemon and a reachable board, starting a daemon lazily
  when none answers. A script that still calls `device provision` gets the ordinary unknown-
  subcommand error.
- **Output grows to what the merged command knows**: `dut`, `hw_id`, `file`, `path` and integer
  `size`, flat, in both modes - the union of the two shapes being merged.
- **Hints name the surviving command.** Every "nothing is published, run X" hint - `device.read`'s
  path-unknown branch, `plugin info`, and `plugin run`'s fallback - now names
  ``hand device setup --from <FILE> --device <hw_id>``.
- **The wire does not move.** The daemon's `device.provision` method, its `{hw_id, path, data}`
  payload, its read-back and byte comparison, and the whole board protocol stay exactly as they
  are: no new method, no new parameter, no new error kind, no `hand-fw` change. What disappears is
  the CLI subcommand, not the operation.

## Impact

- Affected specs: `device-management` (five requirements rewritten - the four that describe setup and
  the one that describes its failures - three cross-cutting requirements reworded to name the
  surviving command, and two `device provision` requirements removed) and `product-plugin` (two hint
  requirements). `ipc-protocol`, `cli-conventions`, `control-link`, `channel-management` and
  `daemon-lifecycle` are unchanged.
- Affected code: `crates/hand/src/{cli,lib,output,plugin_info}.rs`, `crates/hand/src/provision.rs`
  (renamed to `setup.rs`), one two-phase entry point in `crates/daemon/src/channel/config.rs`
  (structure, visibility and the package build it now performs - nothing there learns about boards
  or the daemon request), both of its callers (`crates/daemon/src/channel/manager.rs`,
  `crates/hand/src/cli.rs`), the daemon-side hint strings in `crates/daemon/src/server.rs`, and the
  tests that pin all of it
  (`crates/hand/tests/{device_setup,cli_shape,output_modes,plugin_info,plugin_run,channel_commands}.rs`,
  `crates/daemon/tests/serve_control.rs`). The two additions are mechanical: `plugin_info.rs` imported
  the old module, and `channel_commands.rs` needed a stand-in where it used to run `device setup`
  offline.
- Documentation: `README.md` and `doc/design.md` describe one command where they describe two.
- Breaking for anyone with `device provision` in a script or Makefile; the replacement takes the
  same `--from` template and adds the binding the bench needs anyway.
