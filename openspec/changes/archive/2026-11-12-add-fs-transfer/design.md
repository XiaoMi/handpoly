# Design

## Context

See `proposal.md` for motivation. The constraints that shape the approach:

- `crates/control-link` already owns the wire format: `cobs.rs`, `cbor.rs`,
  `frame.rs`, `message.rs` (typed request/result builders) and `link.rs` (the
  session: id allocation, one outstanding request, budget, counters). Its core is
  generic over `Read + Write`, so a fake board is a test double, not a simulation.
- `crates/hand/src/status.rs` opens a control port and exchanges one `ping`
  without a daemon, so there is precedent for the CLI talking to a board
  directly; the daemon owns channels, not the control link.
- `hand-fw` implements the firmware half by reading this repository's spec and
  fixtures. It currently has no store: the 64 KB flash region at `0x001EF000` is
  reserved but written by nothing, and MicroPython's `os`/VFS is compiled out.
  So no path writes to a board today — not through the control link, and not
  through the REPL.
- Archived decisions this design inherits: the board holds an opaque projection
  (plugin bytes, script bytes, digests, alias) and never parses or compares it;
  recovery from a bad write is re-running the installer, with no generations and
  no double buffering; `device setup` is the only writer of board contents.
- Nothing reads the version-0 documents in the field yet, so a compatible
  extension is cheaper than a version bump.

## Goals / Non-Goals

**Goals:**

- One contract for moving files by path onto and off a board, pinned byte for
  byte by fixtures, implementable by firmware without inventing semantics.
- A block size that maps to one flash erase sector, so firmware never has to
  buffer a partial sector.
- Host clients that present file semantics and hide block iteration.

**Non-Goals:**

- Any command. `device setup` wiring is the next change; nothing in the CLI calls
  these methods here.
- Any board-side policy that the host must understand: layout, allocation,
  reclaim, compaction, resume.
- Content integrity as a protocol concern (see the checksum decision below).
- Directories, permissions, timestamps, or a VFS. MicroPython stays without `os`.

## Decisions

### File transfer methods, not a store with commits

The unit is a file, named by a path: `fs.put`, `fs.get`, `fs.list`, `fs.remove`.
Earlier candidate designs made the unit a block or a store session (`blob.write`
plus `blob.commit`, plus `store.commit` to reconcile the whole set). Those were
rejected because they leak store semantics into the host: the host would have to
know a transaction boundary, a manifest, and what "the whole set" means, and the
board would have to implement a commit marker that the archived rulings
explicitly refuse. File semantics also give deletion and inventory for free,
which a raw block API cannot express.

`fs.list` and `fs.remove` are therefore part of the first contract rather than
later additions: without them the host can never make a board match a template
(replacing a file is a put, but removing a stale one is not expressible), and it
can never observe what a board currently holds.

A listing is deliberately best-effort. It fills one frame and the board decides
what it reports, because the alternative — a page cursor, a completeness flag and
a host loop — buys a guarantee the installer does not need: it derives the path
set it must write from the template, and uses a listing only to tidy up. When a
listing is truncated the host removes what it was told about and moves on; a
future change can add a cursor additively if a caller ever needs a full inventory.

### The frame ceiling rises to 4608 so one block is one sector

A 4096-byte data payload cannot fit a 4096-byte frame: COBS adds up to 17 bytes,
the CBOR envelope needs roughly 40 to 185 depending on the path, and the two
delimiters add 2 more. 4608 is a 256-byte multiple above that worst case and keeps the arithmetic
legible.

Alternatives: keep 4096 and use 3840-byte blocks (also a page multiple, but a
block then straddles an erase boundary and firmware must carry the sector
boundary in its write cursor); raise to 8192 (twice the RAM for headroom nothing
needs). 4096 data bytes equal one erase sector, so a transfer's block loop and
the store's erase loop have the same shape.

The cost is in firmware RAM, not in this repository: `hand-fw` must raise its
receive and transmit arenas from 4096 to one maximum frame. A transmit arena
smaller than one frame would refuse a full-block reply whole, because outputs are
queued whole or refused whole.

### One request per block, no streaming mode

Each block is its own request with an explicit `offset` and the file's `size`.
The session rules already give what a stream would need: one outstanding request,
monotonic ids, ordered answers. A streaming mode would have to add flow control,
partial-frame reads and its own error recovery on top of a transport that
deliberately has none.

`size` travelling with every block is a redundancy that buys statelessness: the
board needs no open/close handshake, and a mismatched `size` is an
`invalid-params` rather than a corrupted file.

### A file is published when its last block arrives

Visibility is the only transactional property the contract states: before
`complete`, `fs.get` serves the previously published file (or `path-unknown`),
and `fs.list` does not show the path. That is enough for the installer to be
safe without a commit verb, and it leaves the board free to write blocks
directly into place, to stage them elsewhere, or to keep the old bytes — all
legal, none observable.

An abandoned transfer is discarded on detach, on a new `offset: 0` at the same
path, or on a transfer starting at another path. `hand-fw` already discards
transport state on detach, so the rule has a precedent in the existing
transport contract. Deliberately discarded: resume tokens, per-file commit,
multiple concurrent transfers, and any board-side journal the host could query.

### No checksum, no digest, in the protocol

The wire carries no CRC and the board never hashes anything. The USB transport
already validates its own packets, and the earlier design reserved a whole-object
CRC32 for exactly this case; that reservation is retired rather than spent,
because a board computing a digest is a board judging content, which the archived
rulings forbid. The host verifies by reading back with `fs.get` and comparing
what it installed. Alternative rejected: per-block CRC (redundancy on a transport
that already has it, and it cannot detect blocks that never arrived), whole-object
CRC32 (the board would become the judge, and a lost reply would look like
corruption).

### Paths are byte-exact keys, not a filesystem

A path is an opaque, validated string; `/product/` is a prefix, never an object.
Fixed slots and numeric target ids were rejected because they cannot host future
product members (`targets`, additional scripts) without a schema change; a
miniature filesystem was rejected because it moves allocation, directory updates
and crash consistency onto the board for no host benefit. Byte-exact matching is
stated because the alternative — case folding or normalisation — would make two
hosts disagree about which file they mean.

### Protocol version stays 0

An old board answers `unsupported-method` to `fs.*` and `malformed-frame` to a
frame above its ceiling, so capability is discoverable without a version field,
and nothing released depends on version 0 meaning "only ping". A bump to 1 would
force every other requirement in the spec to be restated in terms of two
versions.

### The client lives in `crates/control-link`, shaped like files

`put_file` and `get_file` on `Link` iterate blocks, `remove` sends one request,
and all three refuse a path the grammar rejects before anything reaches the wire;
`list` validates nothing because it carries a prefix, which is not a path. No new
crate, no daemon involvement, no changes to `crates/hand`. `get_file` checking the
total length matters: a reply that stops early is otherwise indistinguishable
from a short file.

### Fixtures pin one vector per frame

`generate.py` gains `put.req.bin`, `put.res.bin`, `get.req.bin`, `get.res.bin`,
`list.req.bin`, `list.res.bin`, `remove.req.bin`, `remove.res.bin` and
`path-invalid.res.bin`, alongside the existing vectors. `put.req.bin` carries exactly 4096 data bytes, so
the frame ceiling and the block size are pinned by bytes rather than by prose,
and the vector is the thing firmware compiles against.

## Risks / Trade-offs

- [Nothing calls the new methods, so a real board may disagree with them] → The
  contract ships with byte vectors and a fake-board test suite first; the next
  change's first real transfer is the acceptance test, and `ping` gives a
  capability probe before any bytes move.
- [A board with old firmware rejects a block-sized frame as `malformed-frame`]
  → The host reports the two failures distinctly (`unsupported-method` for the
  methods, `malformed-frame` for the ceiling) so an operator learns "firmware too
  old" instead of "protocol bug".
- [Nothing detects content corruption] → Accepted: the board must not be the
  judge, so the host reads back and compares; a silently corrupted block surfaces
  on the next `get`, not at install time.
- [A multi-file install is not atomic: a transfer interrupted between files
  leaves a board holding a mix] → Accepted and inherited from the archived
  ruling; recovery is re-running the installer, and the next change must say so
  in its failure output.
- [A renamed product file leaves a stale path that no one deletes] → The host has
  `fs.list` and `fs.remove`, so tidying is expressible; the board never
  garbage-collects by intent.
- [A truncated listing can leave a stale path behind] → Accepted: `fs.list` is
  best-effort within one frame, tidying is best-effort with it, and install
  correctness never depends on a listing — the template is the authority for what
  must be present.
- [The host cannot know the store's capacity] → Deliberate: `store-full` is the
  answer, and pre-negotiating a manifest would require the host to understand
  block allocation.
- [Raising the ceiling touches every existing oversize test and the transport
  arenas in the other repository] → The change is one constant per side; the
  spec's oversize scenario and the fixtures carry the number so a mismatch is
  caught by tests rather than by a bench failure.

## Migration Plan

No data or configuration migration: nothing released encodes these frames. The
order that avoids a half-working bench is: this contract and its fixtures first,
then `hand-fw` (arenas plus store implementation, a separate change), then
`device setup` wiring. A board older than the firmware change keeps working with
every command that exists today; only the new methods and the larger frames are
missing, and both answer with a kind the host can name.

Old fixture digests change only where the ceiling appears in an assertion;
`generate.py --check` is the gate.

## Open Questions

- The store's capacity, layout and reclaim policy are `hand-fw`'s business and
  change no host-visible rule; the contract only requires that an impossible
  transfer is refused as `store-full` within the exchange budget.
- Whether `fs.list` ever needs to report a per-file install marker is deferred;
  the installer can express that with an ordinary file, and adding a member later
  is additive.
