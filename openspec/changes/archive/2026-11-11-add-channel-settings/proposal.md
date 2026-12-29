# Proposal: write channel settings and tolerate a broken file

## Why

Channel settings are per-DUT configuration, but today the only way to change
them is to hand-edit a JSON file under
`${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`. Every field, its allowed
range, and the alias rules have to be remembered, and one typo makes the daemon
fail every channel command with `config-invalid` — a single bad character
removes `ls`, `read`, `attach` and `send` until someone fixes the file.

Two changes fix that.

## What changes

- `hand channel set <CHANNEL> [--dut <DUT>]` writes settings into the selected
  DUT's configuration file: `--baud`, `--data-bits`, `--parity`, `--stop-bits`,
  `--flow-control`, `--line-ending`, `--buffer-bytes`, at least one of them.
  It resolves the file from configuration alone, so it works with the board
  unplugged and no daemon running; it changes only the fields it names, keeps
  the rest of the file including its key order, validates the target file and the
  rendered document with the daemon's own rules while tolerating broken sibling
  files, and writes the document in one pass. There is no lock and no temporary file: two overlapping runs can leave
  one document followed by part of the other, and a write that fails or is
  interrupted can leave an empty or partial file.
- A daemon whose channel configuration does not validate logs one warning naming
  the failure and keeps running the last whole-directory configuration that did
  validate, instead of failing every channel command as `config-invalid`. Before
  any valid load it runs the documented defaults. `device.list` keeps its
  identity behaviour.
- The warning is user-visible: `hand channel ls` prints it on stderr, and
  `hand channel ls --json` carries it as an optional `warning` member, omitted
  when the last load validated.
- A `set` that finds the file changed under it (different modification time or
  size) still writes and reports `warning: "configuration file changed on disk
  during this write"` instead of retrying or failing.

## Out of scope

- No lock, no compare-and-swap, no read-modify-write retry, no temporary file and
  no atomic rename: overlapping writes can interleave, and an interrupted write
  may leave the file empty or partial.
- No new error kind; failures use `invalid-request`, `config-invalid`,
  `channel-not-found` or `internal`.
- No alias editing or clearing through `channel set`; aliases stay a file edit.
- No file creation: a DUT file carries `alias` and `hw_id` and stays hand-made.
- No new IPC method and no protocol version change: the `channel.list` result
  gains one optional member. No lease, reservation or state change.
- No change to the configuration file format or its location.
- No directory-wide precondition on a write: a broken sibling is skipped, never a
  reason to refuse one.
- No change to the daemon's own directory-wide rules, its warning or `channel ls`.

## Impact

- `crates/daemon/src/channel/config.rs` gains the writer and the DUT/channel
  resolution that a configuration-only command needs, reusing the loader so the
  CLI never grows a second schema.
- `crates/daemon/src/channel/manager.rs` keeps the last valid configuration,
  logs the deduplicated warning, exposes it, and stops recording a fatal
  configuration error.
- `crates/contracts/src/channel.rs` gains the optional `warning` member on the
  `channel.list` result; protocol `1` and every existing member are unchanged.
- `serde_json` gains `preserve_order` so a write keeps the file's key order,
  which adds `indexmap` to `Cargo.lock`.
- `crates/hand/src/cli.rs` and `crates/hand/src/output.rs` gain the subcommand
  and its result rendering.
- Tests: writer unit tests, daemon degradation tests, and CLI tests that write
  into a temporary `XDG_CONFIG_HOME`.
- Four MODIFIED requirements and one ADDED requirement in `channel-management`;
  `ipc-protocol` and `cli-conventions` are unchanged, because an optional result
  member changes neither the protocol version nor the CLI's conventions.
