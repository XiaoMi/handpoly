# Proposal

## Why

The `hand` repository's active change `add-fs-transfer` raises the control link's
frame ceiling from 4096 to 4608 bytes, delimiters included, so that one 4096-byte
file block — one flash erase sector — fits in one frame. This firmware implements
the other end of that ceiling, so it cannot receive a block until its own limit
moves with it. Doing that here, ahead of any `fs.*` method, keeps the frame size a
single constant per side rather than a number two repositories drift on.

## What Changes

- **The frame ceiling becomes 4608 bytes, delimiters included.** `FRAME_LIMIT`
  and the frame/encode buffers derived from it move together, and the firmware
  answers `unsupported-method` (not `malformed-frame`) to a well-formed 4608-byte
  frame it has no method for — so the ceiling is verifiable on a bench before any
  method needs it.
- **The receive buffer and the output arena both become 4608 usable bytes.** The
  input ring must hold one maximum request frame; the output arena must hold one
  maximum answer frame. The arena is raised now rather than when a 4096-byte
  `fs.get` result first arrives, because leaving it at 4096 would let the wire
  format allow a frame the transport can never queue whole.
- **The duplicate-key table is re-derived for the new ceiling, not deleted.** Its
  size and its stated safety argument both come from the frame size ("2048 slots
  are more than the 2046 labels a frame can hold"), so at 4608 the argument stops
  holding, though no payload expressible in one frame could actually fill it. It
  grows to 2304 slots, which is more than the 2301 members a 4606-byte payload can
  hold at two bytes each, and the comment states that bound instead. Exact detection of a repeated key of
  *any* kind stays, because the wire format requires it without qualification;
  narrowing it to the keys this firmware interprets was considered and rejected.
- **The three tests whose numbers were hand-derived from 4096 are re-derived, not
  renamed.** The output arena's wrap and refusal cases embed 4096 arithmetic and
  would otherwise pass while testing nothing; the input overflow and the frame
  boundary cases would fail, which is the good outcome.
- **BREAKING** for a host older than the sibling `hand` change: that host keeps
  its 4096 limit and refuses a block-sized frame. A host that already speaks 4608
  is unaffected by anything here.

## Capabilities

### New Capabilities

None. The ceiling and the duplicate-key rule both belong to capabilities this
firmware already owns; a second capability for the same bytes would split one
contract in two.

### Modified Capabilities

- `control-link-protocol`: the frame ceiling in "Oversize frames are discarded"
  becomes 4608.
- `control-link-transport`: "Input buffering capacity" becomes 4608 received
  bytes, and the overflow example's numbers move with it; "Whole-output
  serialization" gains the arena's obligation to hold one maximum frame.

## Impact

- `port/ctl_link.h`: `HAND_CTL_RX_CAPACITY` and `HAND_CTL_TX_CAPACITY` 4096 → 4608,
  plus the comments that name the byte that does not fit.
- `port/ctl_proto.c`: `FRAME_LIMIT` 4096 → 4608; `KEY_SLOTS` 2048 → 2304 with its
  invariant comment re-derived for a 4606-byte occupied payload; the comment's
  "come near it" clause, stale at a 4608 ceiling, corrected.
- `tools/test_ctl_link.c`, `tools/test_ctl_proto.c`: capacity, wrap, refusal,
  overflow and frame-boundary cases, expressed relative to the capacity rather
  than to 4096 where possible; `TEST_FRAME_MAX` raised above one frame.
- `CMakeLists.txt`, `src/main.c`, `tools/test_port.sh`: comments that state the
  old size.
- `.bss`: +2 KB for the larger buffers and arenas, +2.3 KB for the wider
  duplicate-key table.
- `hand` (separate repository, separate change): its frame ceiling and fixtures
  are already in flight there; nothing is copied from it, and no rule of its
  contract is narrowed on this side.
- No method, no store, no CLI surface: this change makes the firmware able to
  receive and answer a 4608-byte frame, and nothing yet sends one.
