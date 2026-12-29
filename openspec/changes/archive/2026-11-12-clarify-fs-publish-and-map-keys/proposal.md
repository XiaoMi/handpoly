# Proposal

## Why

Two statements in the `control-link` spec claim more than either end can hold.

The first is `fs.put publishes a file on completion`: it requires the board to
serve the file previously published at a path for the whole of a rewrite. That
forces two copies of a file at once, and the firmware's data region is 64 KB, so
a file could never exceed about half of it. The archived `add-fs-transfer`
design already assumed otherwise ("it leaves the board free to write blocks
directly into place"). The human has ruled that the firmware store writes in
place, because 64 KB cannot hold two copies; the wire sentence must therefore
admit that behaviour rather than assume a board that keeps the old file. The
requirement, not the design, is the sentence that moves.

The second is the map rules. "Unknown and missing map members" says a key this
version does not define is ignored, but the decoder matches only text, byte
string and integer labels: a `null`, boolean, array or map key is refused as
`malformed-frame` before the ignore rule can apply. Both readings are defensible
from the text; only one describes the board.

## What Changes

- **A rewrite need not keep the old bytes.** Until a file's last block arrives,
  `fs.get` SHALL answer `path-unknown` or serve the bytes the file held before
  the rewrite where the board kept them. A board that keeps the old copy still
  conforms, and a board that overwrites in place conforms by answering
  `path-unknown`; an abandoned rewrite on such a board leaves the path absent.
- **Map keys are text, byte strings or integers.** A key of any other type is a
  malformed frame: the board's decoder already refuses it, and this change makes
  the host decoder refuse it too, so the two ends agree on the same rule.

Protocol version stays 0: an older board that kept the old bytes still
conforms to the relaxed sentence, so no host release depends on the order of
these edits.

## Impact

- `openspec/specs/control-link/spec.md`: the publish requirement and the map-key
  requirement, with one scenario added for an abandoned rewrite and one for a
  key of the wrong type.
- `crates/control-link/src/cbor.rs`: the host decoder refuses a map key that is
  not text, a byte string or an integer, which it accepted before.
- `crates/control-link/tests/vectors.rs`: an in-place mode for the board double,
  so both permitted rewrite outcomes are tested rather than assumed. No host path
  depends on a rewrite keeping the old bytes: the client returns only when a put
  reports `complete`, and provisioning reads back only after that.
