# Design

## Context

See `proposal.md` — Why. The constraints that shape the approach:

- `port/ctl_link.c` is pure C11 with no SDK headers: an input ring of
  `HAND_CTL_RX_CAPACITY` usable bytes with one spare slot, and an output arena of
  `HAND_CTL_TX_CAPACITY` usable bytes holding whole outputs back to back. Both
  capacities are the two numbers the wire format's ceiling governs on this side.
- `port/ctl_proto.c` holds `FRAME_LIMIT` (4096), derives `FRAME_ENCLOSED_MAX` and
  `COBS_PAD` from it, and decodes COBS **in place** in `frame_bytes`, so a decoded
  payload is never longer than its COBS form. Responses are built into
  `out_bytes` past `COBS_PAD` and encoded back over the front of the same buffer,
  so one buffer carries both the CBOR item and its frame.
- The duplicate-key check is a fixed-size, open-addressed table
  (`key_data[2048]` + `key_kinds[2048]`, 18 KB of `.bss`), closed with a probing
  loop that only terminates because a free slot always exists. The module's own
  comment states why: 2048 slots exceed the labels a 4096-byte frame can hold.
  Every label the module interprets is also fetched separately through `map_get`,
  and that fetch already detects a duplicate of the label it searches — so the
  table's only unique contribution is duplicates of labels nothing fetches.
- `tools/test_ctl_link.c` and `tools/test_ctl_proto.c` are host tests that compile
  the same sources with no board attached; the protocol test reads the `hand`
  repository's canonical vectors in place (`HAND_REPO_DEFAULT=../hand`), so this
  repository keeps no copy.
- The vendored submodules are checked out, so the codec can be read rather than
  assumed: `lib/qcbor` is v1.6.1. Every label the firmware fetches is fetched
  through `QCBORDecode_GetItemInMapSZ`, which already fails a duplicate of the
  label it searches (`inc/qcbor/qcbor_spiffy_decode.h:968-988`). The codec's label
  comparison covers integer and string labels only (`src/qcbor_decode.c:151`);
  a label of any other type never matches, which is why the module's own table
  cannot compare one either and refuses it instead.

## Goals / Non-Goals

**Goals:**

- One number moves on this side, and every buffer, arena and test boundary moves
  with it by construction rather than by arithmetic done in a test literal.
- The duplicate-key table's stated bound is re-derived from the new constants
  instead of being left stale, and a stress case exercises it at the size one
  frame can actually carry.
- The firmware answers a well-formed 4608-byte frame today, with no method that
  would need one, so the ceiling is provable before `fs.*` exists.

**Non-Goals:**

- Any `fs.*` method, any store, any flash write, any change to the 4 KB stack
  budget or to the io-task structure.
- Any change to the wire format's method set, error kinds, or field names.
- Optimizing the COBS/CBOR hot path. The duplicate-key walk becomes cheaper as a
  side effect, not as a goal.

## Decisions

### 4608 is taken from the sibling change, not re-derived here

The ceiling's justification lives in `hand`'s `add-fs-transfer` design, and its
arithmetic checks out: a `fs.put` request with 4096 data bytes and a 128-byte path
encodes to a 4284-byte CBOR payload; COBS output is at most `n + 1 + floor(n/254)`
— one code byte per zero or per 254 non-zero bytes, and never more, because a zero
consumes a code byte and contributes no data byte — so the payload grows by at
most 18, and the two delimiters add 2: **4304 bytes, 304 under the ceiling**.

One correction for the other repository, not for this one: its design says 4608 is
"the smallest 256-byte multiple above that worst case", which would be 4352. The
number is safe either way, and re-deriving it here would create a second source of
truth. This repository takes 4608 as given.

Alternatives: derive the number locally (two owners, guaranteed drift); keep 4096
and refuse a block-sized frame (the transport then cannot carry the method the
wire format defines).

### The receive buffer and the output arena both become 4608

The input ring must hold one maximum request frame, or the transport's "a host
writing one frame is not truncated" claim is false at the new ceiling. The output
arena must hold one maximum answer frame, or a method whose result is a 4096-byte
block would have its answer refused whole — the wire format would allow a frame
the transport could never deliver.

Only the input ring is forced by *this* change: no answer today exceeds 113 bytes.
The arena is raised now because its capacity is a second copy of the same number,
and a later change that forgets it produces a failure that looks like a protocol
bug. The cost is 512 bytes of `.bss`; the alternative is a latent asymmetry.

Capacity stays *exactly* one frame, not "one frame plus slack": the transport
spec's whole point is that the boundary is testable, and the only place the link
has flow control is the USB endpoint's NAK, which covers the moments the io task
is busy elsewhere.

### `frame_bytes` and `out_bytes` follow `FRAME_LIMIT`; `COBS_PAD` stays exact

`FRAME_ENCLOSED_MAX` and `COBS_PAD` are already derived, so they follow the
constant. `COBS_PAD` = `1 + FRAME_LIMIT/254` = 19 is exactly the largest overhead
for any enclosed run of at most 4606 bytes (`floor(4606/254) + 1 = 19`), so the
encoder's borrowed front space remains sufficient and no third buffer appears.

### The duplicate-key table is resized, and its bound re-derived

The wire format requires a receiver to fail *any* repeated key as
`malformed-frame`, without qualification, so only detection that covers every key
satisfies it. That was weighed against deleting the table and narrowing the rule
to the labels this firmware interprets — smaller, and the codec's
`QCBORDecode_GetItemsInMap` would have done the work in one traversal — and the
narrowing was rejected: it would make this repository's contract disagree with the
wire format's, and the fix for that lives in the other repository.

Keeping every key exact leaves three ways to detect a duplicate:
an open-addressed hash table (what the code does), a sorted index of label
slices (≈ 4.6 KB, and an insertion sort whose worst case is over a million label
compares on the io task), or an O(n²) pairwise re-walk (millions of QCBOR item
decodes). The hash table is the only one that is O(1) per member, so it stays and
grows: **2048 → 2304 slots**.

The bound is rebuilt from the new ceiling rather than carried over. A 4606-byte
enclosed payload (4608 less the two delimiters) spends at least one byte on the
map header — three once it holds more than 255 members — and at least two on each
member, a one-byte label and a one-byte value, so it holds at most 2301 members,
and 2304 slots therefore always leave one free. The module's comment states that
arithmetic instead of the old ceiling's. The cost is 2304 − 2048 slots × 9 bytes
≈ +2.3 KB of `.bss`.

2048 slots would in fact still have worked: filling them needs 2048 *distinct*
labels, and a 4606-byte map can hold only about 1400 — 50 one-byte labels, 976
two-byte labels, and roughly 390 three-byte labels in what remains. That argument
is three lines long and breaks if a future CBOR form changes the counting, which
is why the trivial members bound is the one written down. The resize buys a bound
anyone can check in one line, not a fix for a live failure.

Note what the table is *for*, now that the codec is readable: every label the
firmware interprets is also fetched through `GetItemInMapSZ`, which already
detects a duplicate of the label it searches. The table's unique job is the
duplicate keys nothing fetches — which is what the wire format's unqualified rule
demands and what the fetched-label check cannot see.

That job has a cost this change inherits rather than introduces: a label the
table cannot compare is refused on its *single* occurrence, because the code
cannot tell a first one from a second. The wire format says a key this version
does not define is ignored at every level, so the two disagree for a `null`,
`true`, `false`, array- or map-labelled member. Keeping the refusal is what makes
the unqualified repeat rule hold for those labels; dropping it would let a repeat
of them pass undetected. Neither side can be satisfied without deciding what
those label kinds mean, so the divergence is recorded as follow-up work rather
than settled here.

### The tests are re-derived relative to capacity, not renamed

Three cases embed 4096 arithmetic:

- `test_arena_wrap` fills 4000 of 4096, leaving a 97-slot tail, then emits 200
  bytes to straddle the arena's end. At 4609 slots the tail is 609 and 200 bytes no
  longer straddle anything: the test would pass while covering nothing. It is
  rewritten as `capacity - 100` filled and a 200-byte output, so the shape of the
  test is independent of the number.
- `test_output_refusals` fills 4000 and expects a 200-byte output to be refused;
  same rewritten expression.
- `test_input_overflow` feeds a 5000-byte run and expects `4096`/`904`; it becomes
  a run of `capacity + 392` with the expected drop count computed from the run's
  length and the capacity, so the assertion states the rule, not the numbers.

The protocol test's boundary cases move to 4608/4609, and `TEST_FRAME_MAX` (4200)
rises above one frame so `build_padded_frame` can construct both. The pad loop's
bound is the same constant, so it follows.

### The ceiling is proved on a bench without any method

A 4608-byte frame whose `method` is undefined must be answered
`unsupported-method`, not `malformed-frame`; 4609 bytes must be answered
`malformed-frame`, `id` 0; and the 4608-byte frame delivered in 256-byte reads
must produce exactly one answer. This distinguishes "the frame was accepted" from
"the frame was refused" using only the method table that already exists, so the
change is verifiable before `fs.*` lands. A `ping` with a text `params` is the
wrong vehicle: it answers `invalid-params` and would look like a refusal.

## Risks / Trade-offs

- [A bench test that passes for the wrong reason: a rewritten wrap test still does
  not wrap] → The tasks assert the arena's fill state (the tail is smaller than the
  emitted output) rather than only that the bytes arrive intact.
- [`.bss` grows by about 4.3 KB — 2 KB of buffers and arenas, 2.3 KB of table —
  while a 160 KB GC heap shares 520 KB of SRAM] → Small against the 520 KB and
  paid once; nothing here is per-frame or on the stack.
- [The table's bound is arithmetic, so no test can prove the 2304th slot is
  never needed] → The comment carries the arithmetic, and a stress case builds a
  map with as many distinct labels as its construction packs into one frame — 1209
  positive integers at this ceiling, and it is not a maximum: a mixed label set fits
  more in the same frame — and asserts the request is answered rather than never
  finishing. Shrinking `KEY_SLOTS` below the number of
  labels that case builds makes it hang on the unbounded probe — which is the
  failure the bound prevents — so that mutation is run under `timeout 5`, and the
  case does not prove the bound, which is why the bound is written down.
- [The encoder's buffer leaves two bytes of slack: an answer item larger than
  about 4587 bytes is refused whole — silently — rather than split, because
  `out_bytes` is sized for a frame and COBS needs its pad] → The same razor existed
  at 4096 and nothing this change adds comes near it (the largest answer is ~4148
  bytes), but the next ceiling change must revisit the encode buffer rather than
  only the constant. Recorded here so it is not rediscovered on a bench.
- [A host older than the sibling change still refuses 4608-byte frames] → Nothing
  sends one until `fs.*` exists, and the two failures are distinguishable
  (`unsupported-method` versus `malformed-frame`) so an operator reads "firmware
  too old" rather than "protocol bug".

## Migration Plan

No data or configuration migration: nothing released encodes a frame above 4096.
The order that avoids a half-working bench is: the sibling `hand` change's frame
constant and fixtures first, then this change, then whatever first sends a block.
A board flashed with this change answers every command that exists today exactly
as before; only the ceiling moves.

Rollback is a single constant per side; no stored bytes are affected.
