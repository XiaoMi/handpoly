# Design

## Context

See `proposal.md` — Why. The constraints that shape the approach:

- The wire format is `hand`'s `control-link` capability: four `fs.*` methods, a
  4096-byte block, a 1-second exchange budget, no checksum, and a file that is
  readable only once its last block arrived. This repository implements it and
  does not restate it.
- The ceiling is already raised (`raise-frame-ceiling`, `a0d35d0`): the receive
  ring, the output arena and the frame limit are 4608, so a 4096-byte block fits
  in both directions and that part needs no further work.
- `0x001EF000`–`0x001FEFFF` is reserved for data and written by nothing.
  `hardware_flash` and `pico_flash` are not linked at all, and the firmware issues
  no erase or program today.
- The io task on core 0 decodes one request per round and writes its answer from
  that round; core 1 runs MicroPython on an 8 KiB stack (`port/core1.c`). An
  answer cannot be produced before the call that produces it returns.
- `port/ctl_link.c` and `port/ctl_proto.c` are pure C11 with no pico headers, and
  `tools/test_ctl_link.c` / `tools/test_ctl_proto.c` drive them on the host. That
  is the testing precedent the store follows.
- MicroPython stays without `os` or a VFS: files are reached over the control
  link, not from Python.

## Goals / Non-Goals

**Goals:**

- A store whose whole state fits one sector-sized structure plus one entry per
  file, so that boot needs no scan and no repair.
- One block = one erase + one program of the sector it already sits on, for every
  block after the first; no allocator, and the only metadata writes are the
  transfer's catalog writes — one to publish a fresh file, two to rewrite a
  published one.
- In-place overwrite, per the human ruling, with an invalidation order that can
  never publish erased bytes.
- A store that is fully testable on the host, including its refusal rules and a
  failing device.
- A write path that is safe with XIP off and core 1 running Python.

**Non-Goals:**

- Compaction, defragmentation or wear levelling. A fragmenting free set is
  answered `store-full`.
- More than one transfer at a time; a resume token; a journal of any kind. The catalog
  copy's completeness marker is the one marker there is, and it guards the catalog, not
  the file data.
- Directories, permissions, timestamps, or a file API inside MicroPython.
- Any content checksum, hash or read-back verification of file bytes.
- Preserving the previous bytes of a file across its own rewrite.

## Decisions

### Two catalog sectors with a sequence number, not one

The catalog is the entire inventory, and a catalog write begins with an erase of
its sector. With a single sector, one torn write — after the erase, during the
program — leaves the store with no entries at all: every file is lost, not just
the one being published. Two copies, each with a monotonic sequence number, cost
4096 bytes of the 65,536 and make that failure recoverable: a write goes to the copy
that is not current, and only a copy whose completeness marker is present and whose
sequence is higher is adopted at boot. The marker sits in the copy's last programmed
bytes, and programming walks the sector upward, so an interrupted write leaves the
marker absent and the older copy — which still names every path it named — in force.
Without the marker the torn copy would be adopted, and the entries after the tear
would vanish from the store's view although their bytes were still in the data
sectors.

Layout:

```
0x001EF000  catalog copy A   magic, version, sequence, 16 entries, commit marker
0x001F0000  catalog copy B   the same
0x001F1000  data sector 0    \
   ...                        > 14 sectors, 57,344 B, a file's contiguous run
0x001FE000  data sector 13   /
```

Entry: `state` (1), run start (1), run count (1), size (4), path length (1),
path (≤128) = 136 bytes; 16 entries = 2176, plus an 8-byte header.

Totals: 57,344 bytes of file capacity, at most 16 paths (a zero-length file costs
no data sector, so entries can outnumber files), and 16 × ~140 bytes of listing,
which fits one 4608-byte frame with the wire format's 128-byte path cap.

### In-place contiguous runs, allocated once at `offset` 0

A file's run is `ceil(size / 4096)` consecutive data sectors, and the block at
`offset` always lands on the run's sector `offset / 4096`. That identity is what
the 4608-byte ceiling was raised for: every block after the first is one erase and
one program, with no read-modify-write, no allocation and no metadata write — the
first block additionally invalidates the path in the catalog, and the last
publishes it.

Allocation happens once, at the transfer's first block, in this order: validate,
check capacity, invalidate the path, release the path's own run, then take a
contiguous run of the required length from the free set — preferring the run the
path just released. Because the old run is released before the new one is chosen,
a rewrite that changes size does not need a second copy of the file. Alternatives
rejected: double buffering (halves capacity to ~28 KB for no host-visible gain),
a log-structured store with compaction (the compaction code is the part most
likely to be wrong, and it buys nothing once in-place is legal), per-block
allocation (a fragmented file then has no `offset → sector` identity, so every
block needs a lookup and a metadata write).

### Invalidate the path before the first erase

The publish rule — visible only when the last block arrived — cannot be honoured
by keeping the old bytes, because in-place overwriting destroys them. So the
order is: mark the path absent in the new catalog copy, then erase and program.
Until the last block it answers `path-unknown`, and the previously published
bytes are gone.

The alternative — keep the entry published and flip it at the end — would let a
power cut leave a published size over erased sectors, which serves 0xFF bytes as
if they were content. That is silent corruption dressed as a successful install,
strictly worse than an absent path, because the host's read-back is the only
detector and it may run days later.

Consequence, and the reason `hand`'s `control-link` sentence needs relaxing: an
abandoned rewrite leaves the path absent, not restored. Accepted.

### Structural validation instead of a catalog checksum

Every entry is checked when a copy is loaded: run inside the data range, run count
consistent with size, path length within the limit and the path starting with `/`.
A copy that fails its magic, version or any entry is not adopted; failing entries
are dropped from the in-memory copy only, and boot never erases or repairs. This
detects the torn write that matters, without a hash where the wire format forbids
content verification.

### The store is pure; the flash is a device behind it

`port/file_store.c` knows sectors, runs, entries and the rules; it reaches flash
through a two-call device interface — rewrite (one safe-zone entry that erases a
sector and programs it) and read — plus a failure return. `port/store_flash.c` implements that interface over `hardware_flash` with
the region's addresses. `tools/test_file_store.c` implements it over a 64 KiB RAM
array and can inject a failing rewrite, which is how the refusal and
failure paths get tested at all: on a board, a flash failure is not reproducible
on demand. Alternative rejected: one file with `PICO_ON_DEVICE` guards, which
would leave the store's rules testable only on hardware.

### The program source is a RAM sector buffer

`flash_range_erase`/`flash_range_program` run with XIP off, so the callback and
everything it touches must be in RAM: the SDK's `flash_safe_execute` calls a
callback marked `__not_in_flash_func`, and that callback may only read RAM. The
store therefore copies the block into a 4096-byte `.bss` buffer before the
call, and the callback does exactly one erase and one program of that buffer.

Copying also decouples the write from the receive ring, which the transport keeps
mutating, and leaves room for the erase-ahead fallback below.

### Every write is issued on core 0; the second core only arms itself

Erase and program are issued from core 0 alone — the io task, the store, and
`flash_safe_execute` — and `port/core1.c` is not modified by this change. The one
thing core 1 must do is register itself as a core core 0 may stop: only core 1 can
call `flash_safe_execute_core_init()`, and without that call the SDK refuses to enter
its safe zone — `flash_safe_execute` returns `PICO_ERROR_NOT_PERMITTED`, asserting
first because `PICO_FLASH_ASSERT_ON_UNSAFE` defaults to 1 — so every store write fails
rather than running unsafely. The call goes
as `hand_vm_main()`'s first statement in `src/main.c`, the function this firmware
itself hands to core 1, before any MicroPython code runs.

The call is a registration, not a flash access: it publishes "I am stoppable" and
never touches the flash controller. Rejected alternatives: a hand-rolled "stop core
1" flag (the VM can be interrupted anywhere, and a cooperative stop is the kind of
thing that works in testing and corrupts a Python frame in the field);
`PICO_FLASH_ASSUME_CORE1_SAFE=1`, which suppresses the stop by asserting core 1
never accesses flash — false while the VM runs from it; and keeping the VM off core
1 entirely, which is a different change.

### A write that cannot be completed answers `store-full`

`hand` ruled there is no seventh error kind, and the reasoning holds: a host's next
step for a capacity fault and for a flash fault is the same — stop, then re-run or
replace the install — so a distinct kind would buy vocabulary, not an action. The
answer's kind therefore stays `store-full`, and its free-text message names the
operation and the address, which is what an operator needs.

### An answer's text is always text

A CBOR text string that is not well-formed UTF-8 makes the host reject the whole
frame, so two rules hold wherever the store puts a path into an answer. A path's
bytes must be UTF-8 wherever they are stored or echoed: the path rule answers
`path-invalid` for bytes that are not text, and the catalog loader drops an entry
whose stored path fails the same check, because a listing would otherwise carry it as
an illegal text string. And a `path-invalid` message is built from the longest
well-formed prefix of the path, cut on a character boundary and never past the
grammar's 128-byte limit, or from the path's byte count when no leading byte starts a
valid character. Both use one predicate, `hand_store_utf8_prefix()`, so "is this
text?" cannot be answered two ways in one firmware.

The causes are two, and both are conditions a function returns rather than a state
the protocol models: `flash_safe_execute` refusing to enter its safe zone or failing
to leave it within the bound, and an address the store computed outside the region.
The refusal and the timeout are one case for the store — it was told the operation did
not complete — because the exit phase can time out after the program itself already
succeeded, and the store must not guess which. The consequence is the same either
way: the catalog is never published, so the worst outcome is a path that reads
`path-unknown` while its sectors hold bytes nobody names.

A sector is rewritten inside **one** entry to the safe zone — its erase and its
program in the same callback — because every entry costs a stop-and-acknowledge
handshake, and a block that erased and programmed separately would pay for two.

The number of rewrites a request can cost is what the bound must survive, and the
worst case is a single-block put to a path that already holds a published file: it
invalidates the entry, rewrites the data sector, then publishes, so three rewrites.
The rest are smaller — a fresh single-block put two, a first block of a longer
transfer two, a middle block one, a last block two, a zero-length rewrite two, a
removal one, and `fs.get` and `fs.list` none. An abandoned transfer adds none of its
own: its run and entry are released either at the detach itself, where no answer is
waiting, or inside the next catalog write the store was going to make anyway. With 100 ms per phase and two phases per
handshake, a handshake costs at most 200 ms, so three of them are 600 ms, and the
erase and page programs are expected to fit in the remaining 400 ms of the one-second
budget, which task 4.1 turns into a measured number.

Both phases' bounds are host cases in the device layer's own test, and the store's
response to a phase that does not come is task 2.7's injected failure — the timing
itself is not reachable on the bench without wedging the second core, which is why the
constant and the bound cases are what the tasks pin. `flash_range_erase` and `flash_range_program` return nothing, so
there is no third cause to detect — and no counter, no assertion and no read-back
to detect it with: the store does not judge content, and this firmware has no
diagnostic reader to publish a count to. The host learns the file is not there; the
message says where.

### Capacity and fragmentation are answered, not managed

The capacity check happens before anything is destroyed, so a refused put leaves
the previous file readable. Fragmentation is not repaired; a transfer that cannot
get a contiguous run is `store-full` even if the free sectors add up. With 14
sectors and files of one to three sectors, that bound is rare, and the code it
avoids — moving live data between sectors with XIP off — is the code most likely
to lose a file.

## Risks / Trade-offs

- [One `fs.put` block — the safe-zone handshake plus rewrites — may exceed the
  1-second exchange budget] → Measured on the bench: 126–133 ms for the worst request,
  so the budget holds without erase-ahead. The fallback stayed unused; if a later
  image or a slower part ever needs it, erase-ahead changes no requirement.
- [Disabling interrupts for a write stalls USB for tens of milliseconds] → The
  host's packets are NAK'd rather than lost, and the receive ring (4608) holds a
  whole frame; the budget covers it. Verified on the bench, not assumed.
- [Core 1 is stopped mid-Python] → A lockout is the SDK's audited path and the VM
  resumes at the same instruction; the observable risk is a delayed heartbeat,
  which the diagnostic sampler will show. No Python-level API is exposed, so no
  Python code can be inside a store write.
- [Wear: every catalog write erases a catalog sector] → Two copies alternate, and a
  fresh file costs one catalog write while rewriting a published one costs two, so
  installing ten fresh files erases each copy about five times. Documented, with the
  sector's endurance in `docs/`.
- [Fragmentation refuses a transfer the free space could hold] → Accepted and
  specified; the host sees `store-full` and the installer has nothing to retry.
- [A refused write is reported as `store-full`] → `hand` ruled out a seventh kind
  because the host's next step is identical; the message names the address, and a
  recurring failure would come back with bench evidence.
- [In-place rewrite loses the old file on abandonment] → Accepted by the human
  ruling; stated in `hand`'s change `clarify-fs-publish-and-map-keys`, which is the
  text to cite until that change is archived and its delta reaches the main spec.
- [No content verification anywhere] → The host reads back and compares; the
  board stays out of judging content.

## Migration Plan

The region has never been written, so there is no format to migrate: the catalog's
magic and version exist for the first image that writes it, not for earlier data.
A board running the previous firmware answers `unsupported-method` to every `fs.*`
request and is otherwise unaffected. Flashing this image leaves stored files
alone (`flash-layout`), and rolling back to the previous image leaves the catalog
in place, unread and untouched, until an image that reads it is flashed again.

## Open Questions

- Closed by the bench: one `fs.put` block measures 44–53 ms, a block that also
  publishes 83–87 ms, and the three-rewrite worst case 126–133 ms on board
  DD8FF4B190955835 with image `v0.1.0-6-ga0d35d0-dirty`. That is 45.8 ms per rewrite
  against a 200 ms handshake allowance, so the one-second budget holds with room and
  erase-ahead is not needed. One board, one image: the numbers are a measurement of
  this part, not a guarantee about another.
