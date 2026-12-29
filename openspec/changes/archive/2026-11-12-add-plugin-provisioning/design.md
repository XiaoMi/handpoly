# Design

## Context

See `proposal.md` for motivation. The constraints that shape the approach:

- `add-fs-transfer` already defines `fs.put` and `fs.get`, the 4608-byte frame,
  the 4096-byte block and publish-on-complete visibility. It deliberately adds no
  CLI caller; this change is that caller.
- `hand-daemon::plugin` already validates `plugin.json`, resolves the `script`
  against the document, and rejects a sibling import. The package builder reuses
  that validation rather than defining a second plugin reader.
- `device setup` is host-only by contract. `device status` is the precedent for a
  CLI command that opens a control port directly, without a daemon.
- `discover_port_map` already projects a board's `hw_id` to its control port.
- The board is an RP2354B whose flash is memory-mapped; the firmware reserves a
  64 KB region. The archived device-setup decisions require the board to store
  bytes without judging content, and recovery to be re-running the installer.
- One slot with no A/B pair, no execution, and `store-full` when the file does
  not fit belong to the firmware change; this change only puts the bytes there
  and reads them back.

## Goals / Non-Goals

**Goals:**

- A package format that is deterministic, byte-testable, and simple enough for a
  C or MicroPython reader: fixed header, fixed entries, zero padding.
- A host command that builds, uploads and verifies one package without changing
  the host binding or requiring a daemon.
- A host-side contract only: the bytes, their layout, and the vector that pins
  both. Board behaviour stays in `hand-fw`.

**Non-Goals:**

- A/B slots, rollback, generations, or a second package.
- Executing the package, native code, an entry point, relocation, an ABI or
  executable permissions.
- Per-section digests, compression, encryption or signatures.
- Putting the alias, the DUT file, channel overrides or the host's absolute plugin
  path inside the package.
- Installing the host binding from `device provision`; `device setup` keeps that
  job.

## Decisions

### A fixed header plus a section table, not TLV

The package is a file, not a wire frame. Its layout is:

```text
offset  size  field
0       4     magic = "HPKG"
4       2     version = 1
6       2     header_len
8       4     total_len
12      2     entry_count
14      2     entry_size = 12
16      N*12  entries: type u32, offset u32, length u32
header_len ... sections, each 4-byte aligned
```

All integers are little-endian. `header_len` is the section-data start, equal to
`16 + entry_count * 12`, which is always a multiple of 4, so the header carries no
padding of its own. `total_len` is the file length and ends
exactly after the last section. Entries are contiguous, with no padding between
them; section payloads are laid out in entry order and separated by zero padding
to the next 4-byte boundary. The current types are `1` (manifest, the exact
`plugin.json` bytes) and `2` (script, the exact script bytes); a version 1 package
carries both. Type `0` is reserved and an unknown type is ignored.

TLV was rejected because it makes a reader scan variable-length tags to find a
section, and it adds rules for tag width, duplicate tags and unknown tags without
buying anything here. A fixed table gives O(1) section lookup and a
partition-table-like extension point. A CBOR container was rejected for the same
reason: the package is at rest, and the control-link CBOR rules are about the
wire, not about flash layout.

### The package carries raw source bytes

The manifest is the bytes of `plugin.json` as written; the script is the bytes of
the script file. Both are read after `Plugin::load` validates them. The package is
therefore deterministic for a given source tree, and a whitespace edit produces a
different package, which is honest: the bytes changed.

Alternative considered: canonicalize the JSON before packaging. That would hide
source edits and require a canonical JSON definition that no other part of the
project uses. The board does not need to parse the manifest to expose it, so raw
bytes are simpler.

### Zero padding is part of the format, not a layout accident

The builder computes the layout in one pass, allocates `vec![0u8; total_len]`, and
then writes only the header, table and payloads. Every gap is therefore `0` by
construction. The format rules are invariants of the bytes, not behaviour of a
shipped reader: a file that breaks one is not a version 1 package, and no
component in this repository decodes one. Task 1.2's decoder is a test double that
checks the builder's bytes against those invariants.

The firmware must not rely on the flash erase state, which is normally `0xFF`.
If it materializes the package in a flash window rather than storing the exact
file bytes there, it must write the zero padding explicitly. A parser that scans
for `0` as a separator would be wrong: payload bytes may also be `0`; the entry's
`length` is the boundary.

### `fs.put` stays the transport; the package is content

No control-link method or wire error kind changes. The package is uploaded to
`/product/plugin.pkg` with the existing `Link::put_file`, which already splits at
4096 bytes and returns only when the board reports `complete`. The existing
publish-on-complete rule gives the package its visibility boundary. The host
reads it back with `Link::get_file` and compares the bytes exactly.

No digest is added to the package or the wire. The board must not become the judge
of content; a host read-back is the verification, and an exact comparison needs no
new dependency. A mismatch fails provisioning; the board keeps what it published,
and re-running the command is the recovery.

### `device provision` is a separate, board-facing command

`hand device provision --from <FILE> --device <HW_ID> [--json]` validates the
template and plugin with the same rules as `device setup`, builds the package, selects
the port `discover_port_map` projects for `HW_ID`, opens it directly, uploads,
reads back and compares. It writes no host configuration and starts no daemon.

Alternative considered: `device setup --push`. It would make one command either
host-only or board-facing depending on a flag and would entangle a host write with
a board write. A separate verb keeps `setup`'s "no board, no daemon" contract
intact. Using an installed binding via `--dut` was also rejected for this change:
it would require a second public plugin loader over DUT files and would make
provisioning depend on a host binding that may be stale. The template is already
the source of truth for the product plugin.

### The board half is the firmware change's

Exposing the published file as one contiguous read-only range, one slot with no
A/B pair, and `store-full` when the file cannot be placed are firmware
obligations: they live in the separate `hand-fw` change and in that repository's
spec, not here. This change stops at putting the bytes on the board and reading
them back. Nothing in this repository can observe that half, so claiming it here
would add rules nothing enforces.

What this change can say about the board is what the transport already says:
`fs.put` publishes on completion, so a runtime that holds the previous file must
be stopped before provisioning a replacement. That is an operator precondition,
not a protocol state — the host cannot detect it over the wire. The command's
documentation says so.

### One new CLI failure kind

A template or plugin fault is `config-invalid`, like `device setup`. A missing
port, failed open or exchange, refused put or byte mismatch is the new
`device-provision-failed`. USB enumeration failure stays
`device-discovery-failed`. The new kind is additive in `contracts` and does not
change any control-link error kind.

The distinction matters because the operator's next step differs: fix the
repository or fix the board connection. Wrapping everything in `config-invalid`
would hide that, and reusing `channel-not-found` would describe a channel the
command never touches.

### A canonical package fixture, generated independently

`openspec/fixtures/plugin-package/` holds `plugin.pkg`, `generate.py` and a
`README.md` that names the pinned manifest and script. `generate.py --check`
reproduces the file byte for byte. The Rust test builds the same package from a
temporary plugin tree and compares it to the fixture, so the host builder and the
firmware's future reader have one byte-level reference.

The fixture uses the same generator style as the control-link vectors: pinned
inputs, no live board capture, and the digest printed by the check.

## Risks / Trade-offs

- [A running plugin still holds the previous file] → An operator precondition,
  not a protocol state: `fs.put` publishes on completion and the host cannot
  detect a live reader. The firmware change owns the single slot; the command
  documents that provisioning is for a stopped plugin.
- [The package does not fit the board's window] → Firmware answers `store-full`
  and the previous file stays published; the host does not pre-negotiate
  capacity.
- [A raw source edit changes the package] → Intended: the bytes are the product.
  The fixture and a deterministic builder make the change visible.
- [Read-back doubles transfer time] → Accepted: it is the only content check the
  architecture allows, and a plugin package is small.
- [Host and firmware disagree about padding or field order] → The package vector
  pins the bytes; the Rust builder test and `generate.py --check` catch drift.
- [Provisioning while the plugin runs] → Documented as unsupported; recovery is to
  stop the plugin, re-run provision, and reload. No rollback is promised.
- [A new CLI error kind ripples through contracts tests] → Additive change; the
  `ALL` list and literal tests cover it once.

## Migration Plan

No data or configuration migration. `device provision` is a new command; existing
`device setup`, `device status` and channel commands are unchanged. A board with
firmware older than `add-fs-transfer` answers `unsupported-method` for `fs.put` or
`malformed-frame` for a block-sized frame, so the command fails without changing
the host binding. The order is: this change and its package fixture, then the
`hand-fw` change that maps the package read-only, then a bench provision. No
control-link protocol version changes.
