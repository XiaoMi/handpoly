# Proposal — add-hand-download

## Why

`hand device setup` can publish a product plugin package and `hand call` can run a
function on the board, but nothing on the host can flash the hardware the product is
about. `define-plugin-download` settled the document side: a `plugin.json` may now
declare a `download` block - the channel a programmer talks over, its argv template,
an image and two hooks - and the loader validates it. That block has no consumer, so
the declaration is inert and a product still needs a person at a terminal to run the
programmer by hand.

This change adds the consumer: one host command that borrows the block's channel,
renders the block's argv, runs the programmer, and gives the channel back.

## What changes

- New top-level command `hand download [<IMAGE>] [--device <DEVICE>] [--target
  <TARGET>] [--json]`. It selects one configured DUT, loads that DUT's product
  document, requires its `download` block, settles the image, resolves the channel
  and the effective baud rate, borrows the channel from the daemon, calls the
  pre-download hook, runs the programmer with the rendered argv, calls the
  post-download hook, and releases the lease - in that order and with the release on
  every path.
- The CLI drives the existing `LeaseSession` (`channel.lend` / `channel.release`) and
  the existing `device.run`; `LeaseSession` loses its `#[allow(dead_code)]` because
  it now has an in-tree caller. No daemon IPC method, no board protocol method, no
  `ErrorKind` and no `hand-fw` change.
- One host-side addition in the daemon: `channel::config::product_dut()` returns a
  configured DUT's file, its loaded `Plugin` and its merged channel settings, so the
  CLI inherits the identity, channel-entry and merge rules instead of restating them.
  Discovery keeps degrading on a broken plugin; this function is fatal, because a
  download cannot run without the document.
- `--target` is reserved: any non-empty value fails as `config-invalid` before
  anything is lent, because this version's block is one unnamed download and declares
  no target.
- The hooks default to the script's convention: a declared name always runs; an
  omitted one runs only when the script defines a top-level `def pre_download(` /
  `def post_download(`, and is skipped otherwise.
- The programmer's stdout and stderr are streamed to the terminal in text mode and
  captured silently in `--json` mode; a non-zero exit is `device-provision-failed`
  carrying the status and the tail of what the programmer printed.
- Evidence: unit tests for `product_dut`, a stand-in daemon that can lend and release,
  and `crates/hand/tests/download.rs` covering the parser, every precheck failure,
  selection, both hook resolutions, the full sequence, a failing child, a failing
  pre-hook and both output modes - then one real acceptance on the attached HAND board
  with the BL618D DUT on `serial:3`.

## Impact

- `crates/daemon/src/channel/config.rs`: new `DutProduct` and `product_dut()`.
- `crates/hand/src/download.rs`: new module; `cli.rs` gains the command, two argument
  screens and the dispatch arm; `output.rs` gains the two renderings; `client.rs`
  drops three `#[allow(dead_code)]` attributes whose reason this change removes.
- `crates/hand/tests/common/mod.rs` gains scripted device-list, channel-list, lend and
  release answers and a connection that serves more than one request;
  `crates/hand/tests/download.rs` is new.
- `README.md` and `doc/design.md` gain the command, its order and its failure
  mapping; `doc/design.md` §4.4 records that a lease may now outlive one request while
  an external programmer runs.
- No firmware, package format, fixture, IPC contract, protocol version or error kind
  moves. A product without a `download` block keeps working exactly as before; only a
  download now refuses one, as `config-invalid`.

## Out of scope

Named targets (`--target` only gets its refusal), multiple images, ordered download
targets, a `tool`/`log_rules` abstraction, reading the board's published manifest as a
fallback, any retry inside the command, and any change to `hand-fw`.
