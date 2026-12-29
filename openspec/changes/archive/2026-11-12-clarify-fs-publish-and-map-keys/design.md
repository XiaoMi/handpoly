# Design

## Context

Both changes are relaxations; neither adds a capability.

- The publish rule. `crates/control-link`'s client iterates blocks and compares
  what it reads back; it never depends on a previous file surviving a rewrite.
  The firmware's 64 KB data region cannot hold two copies of the largest file it
  must accept, and the human ruled in-place is required, so the requirement's
  "SHALL serve the file previously published" becomes "answer `path-unknown` or
  serve the bytes the file held before, where the board kept them".
- The key rule. `QCBORItem_MatchLabel` compares int, text and byte-string
  labels, so `null`, boolean, array and map keys fail to match and surface as a
  decode fault. Writing "a map key SHALL be text, a byte string or an integer"
  states the refusal the implementation already performs, and leaves the
  unknown-key rule meaningful for the three types that can match.

## Decisions

### Relaxation, not a new mode

The sentence admits two behaviours rather than requiring one, because the choice
belongs to the board: a board with room may keep the old copy, and a board
writing in place answers `path-unknown`. A host can tell them apart by reading,
and must not depend on which it gets — `fs.put` reports `complete`, and a host
that needs the old bytes has the file it just uploaded.

### A detach mid-rewrite loses the old file

This is the cost of in-place writing, and the spec states it rather than hiding
it: recovery is re-running the installer, which the archived `add-device-setup`
decisions already accept.

### The key rule goes with the map rules, not with the codec

The decoder's label matching is an implementation detail; the contract is that a
key must be one of the three label types this version defines. Placing it in
"Unknown and missing map members" keeps both rules that mention keys together.

## Risks

- [A host assumes the old file survives a rewrite] → The requirement now says
  both outcomes are legal; a host that needs the old bytes must keep its own copy.
- [The two permitted outcomes need evidence] → The board double in
  `crates/control-link/tests/vectors.rs` already pins the keep-the-old-copy
  branch; task 3.1 adds an in-place mode and a test that a mid-rewrite detach
  leaves `path-unknown`, so both legal outcomes are exercised rather than
  assumed. No wire byte changes, so no vector is affected.

## Migration Plan

None. Protocol version 0 is unchanged, and both behaviours conform to the new
text, so no firmware or host release depends on the order of these edits.
