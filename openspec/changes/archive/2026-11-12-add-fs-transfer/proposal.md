# Proposal

## Why

The board cannot receive bytes. Version 0 defines exactly one request method,
`ping`, caps a frame at 4096 delimiters included, and defines no method that
carries a value larger than one frame — so `device setup`, which is meant to
initialize a board for debugging one product, has nothing to write with. Its
board-side write was deferred when it shipped, and the firmware half of it
(`hand-fw`) still has no store at all.

Before any verb pushes a product onto a board, the transfer itself has to exist
as a contract both repositories implement. This change adds that contract and the
host half of it; it deliberately adds no command, so the wire format can land,
be pinned by fixtures, and be implemented by firmware before a verb depends on
it.

## What Changes

- **The frame ceiling rises from 4096 to 4608 bytes**, delimiters included, so a
  4096-byte data payload fits: a block's data member is then one flash erase
  sector, and a file is a whole number of blocks plus a tail.
- **Four file-transfer methods join the version-0 method set**: `fs.put`,
  `fs.get`, `fs.list` and `fs.remove`. A path names a file; a file is published
  when its last block arrives, not before; `fs.remove` is idempotent; `fs.list`
  returns only published files, sorted by path bytes, and only as many as one frame
  carries — what is reported is the board's call, not a promised full inventory.
- **A path grammar** is pinned: UTF-8, absolute, slash-separated, no empty, `.`
  or `..` segment, no trailing slash, no NUL, at most 128 bytes, matched byte for
  byte. There are no directories: `/product/` is a prefix, never an object.
- **Three error kinds are added** — `path-invalid`, `path-unknown`,
  `store-full` — because the existing three cannot express a rejected path, a
  missing file, or a full store without abusing `invalid-params`.
- **The wire carries no integrity check.** `fs.put` is deliberately the
  over-frame method that the "no per-frame checksum" requirement reserved, and it
  carries no CRC: the board stores and returns bytes, and the host is the only
  judge of content.
- **The protocol version stays 0.** An older board answers `unsupported-method`
  for the new methods and `malformed-frame` for the new frame size, so both ends
  are distinguishable without a version bump.
- **Canonical vectors are extended** to pin every new frame, including one
  `fs.put` whose data is exactly 4096 bytes, so the frame-size boundary is a
  byte-level contract rather than a comment.
- Host side: `crates/control-link` gains `put_file`, `get_file`, `list` and
  `remove`, which hide block iteration behind file semantics.

Out of scope, deferred to later changes: wiring `hand device setup` to push
anything (its own change), the `hand-fw` store implementation and control-link
handlers, content digests as protocol concepts, directories and permissions, and
compaction or any capacity negotiation — the board answers `store-full` and the
host reacts.

## Capabilities

### New Capabilities

None. The wire format, its method set and its error kinds already belong to one
capability; a second capability for the same bytes would split one contract in
two.

### Modified Capabilities

- `control-link`: the frame ceiling becomes 4608; the method set grows from
  `ping` to five methods; the error kinds grow from three to six; the "no
  per-frame checksum" requirement now has to describe the over-frame method it
  anticipated; and the canonical-vector requirement names the new fixtures.

## Impact

- `openspec/specs/control-link/spec.md`: frame limit, method set, error kinds,
  no-checksum requirement, four new method requirements, path grammar, and file
  visibility.
- `openspec/fixtures/control-link/`: `generate.py` and new vectors for `fs.put`,
  `fs.get`, `fs.list`, `fs.remove` and a rejected path.
- `crates/control-link`: request and result types for the four methods, path
  validation, and the file-shaped client methods.
- `doc/design.md`: the control-link section states the transfer contract, the
  4608/4096 alignment and the deliberate absence of a wire checksum.
- `hand-fw` (separate repository, separate change): the receive and transmit
  arenas must hold a 4608-byte frame, and a store must exist behind the four
  methods. That repository reads this contract; nothing here is copied there.
- No CLI surface changes: no command consumes the new methods in this change.
