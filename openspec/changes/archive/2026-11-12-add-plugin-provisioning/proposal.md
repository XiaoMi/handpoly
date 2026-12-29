# Proposal

## Why

`device setup` installs a host-side binding and validates the product plugin, but the board still receives no plugin at all: the script and `plugin.json` exist only on the PC, and the transfer contract added by `add-fs-transfer` has no caller. A product plugin therefore cannot travel to a board as one artifact, and a board cannot expose it read-only for its runtime.

## What Changes

- **A product plugin package** is defined: a little-endian `HPKG` header, a fixed-size section table, and zero-padded sections carrying the exact `plugin.json` and script bytes. Sections are aligned and separated by zero bytes; the entry table itself is contiguous.
- **`hand device provision --from <FILE> --device <HW_ID> [--json]`** validates the same template and plugin `device setup` accepts, builds the package, uploads it with `fs.put` to `/product/plugin.pkg`, reads it back with `fs.get`, and compares the bytes. It writes no host configuration and starts no daemon.
- **The board half is carried by the firmware change**: exposing the published package as one contiguous read-only range, one slot with no A/B pair, and `store-full` when it cannot be placed are stated and implemented in the separate `hand-fw` change. No rule about them enters this repository's specs, because nothing here can observe them.
- **A canonical package vector** pins the header, section table and padding under `openspec/fixtures/plugin-package/`.
- **One CLI failure kind, `device-provision-failed`**, distinguishes a board that could not be reached or did not confirm the package from a template fault (`config-invalid`). No control-link wire error kind changes.
- No new transfer method: the package uses the existing `fs.put` and `fs.get` from `add-fs-transfer`.

Out of scope: A/B slots, executing the package, ABI or relocation, per-section digests, alias or DUT channel overrides inside the package, installing the host binding, and any daemon method.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `product-plugin`: adds the package format, its header, its padding and bounds, and the canonical vector.
- `device-management`: adds the `device provision` command, its arguments, output and failure boundary.

## Impact

- `openspec/specs/product-plugin/spec.md`: the package format, its header, padding and bounds, and the canonical vector.
- `openspec/specs/device-management/spec.md`: the provisioning command.
- `openspec/fixtures/plugin-package/`: generator, README and the canonical package.
- `crates/daemon/src/plugin_package.rs` (new): package builder and its tests.
- `crates/daemon/src/channel/config.rs`: template resolution shared with `device provision`.
- `crates/hand/src/provision.rs` (new), `crates/hand/src/cli.rs`, `crates/hand/src/output.rs` and `crates/hand/src/status.rs`: command, direct control-link upload, output, and the control-port opener both commands now share.
- `crates/hand/src/{lib,main}.rs`: the binary becomes a thin call into a library, so the command and its failure paths are driven by tests rather than a spawned process.
- `crates/contracts/src/error.rs`: `device-provision-failed`.
- `crates/hand/tests/`: command shape, no-port failure and package read-back tests.
- `doc/design.md` and `README.md`: package format, provisioning flow, and the capability list.
- `hand-fw` (separate repository, separate change): place `/product/plugin.pkg` contiguously in its read-only window and expose the range; no A/B and no execution.
