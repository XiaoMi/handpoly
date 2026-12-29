# The file store

The files a host transfers over the control link (the `fs.*` methods of the wire
format's `control-link` capability) live in the 64 KB flash region that the
`flash-layout` spec reserves for data, `0x001EF000`–`0x001FEFFF`. This document
describes how that region is laid out, what the store does when a transfer cannot
be completed, and what an operator should expect from it over time.

The authority for the behaviour is the `file-store` spec
(`../../openspec/specs/file-store/spec.md`, synced from the archived
`2026-11-12-add-file-store` change). This page is the explanation, not a second
specification: where the two differ, the spec wins.

## Layout

```
0x001EF000  catalog copy A     8-byte header, 16 entries, then the commit marker
0x001F0000  catalog copy B     the same
0x001F1000  data sector 0   \
   ...                       > 14 sectors, 4096 bytes each, 57,344 bytes
0x001FE000  data sector 13  /
0x001FF000  the region's end: nothing of the store is at or above it
```

The two catalog sectors hold the whole inventory and no file bytes; the fourteen
data sectors hold file bytes and nothing else. `0x001FF000` and above belongs to
the erratum sector and the image, and no store write may reach it.

A catalog sector is one fixed-size image: an 8-byte header (`H`, `S`, a format
version, a 32-bit sequence number), sixteen 136-byte entries, and then the
completeness marker in the sector's last four bytes. An entry carries a state byte
(`free` or `published`), the run's first data sector, the run's sector count, the
file's size, a path length and up to 128 path bytes. The fixed size is what lets a
copy be written from one RAM image and read back without a scan.

The marker is what makes an interrupted program recognizable. The sector is
programmed upward, header first and marker last, so a write that stops part-way
leaves the marker absent while the header and the first entries still look valid.
Without it that copy would be adopted, and the entries after the tear would vanish
from the store's view even though their bytes were still in the data sectors. The
marker lives inside the sector image — the last four bytes of the 4096 the device
programs, not a byte past its end.

A file occupies `ceil(size / 4096)` *consecutive* data sectors: its **run**. The
block a transfer carries at `offset` is always written to the run's sector
`offset / 4096`, so one block is one erase and one program of the sector it already
sits on. A file of size zero occupies no data sector.

At most sixteen files are held (a zero-length file costs no data sector, so
entries can outnumber files), which is why a listing of every entry with 128-byte
paths always fits one frame.

## Boot

The catalog is the whole recoverable state. At boot the store reads both copies
and adopts the one with the higher sequence number: a catalog write goes to the
copy that is *not* current, and only a copy whose completeness marker is present
and whose sequence is higher is adopted. Each entry is then checked structurally — its run inside the data region,
its run count consistent with its size, its path length within the limit and the
path starting with `/`. An entry that fails is dropped from the in-memory copy
only: boot reads no data sector, never erases and never repairs. A path's bytes must
be well-formed UTF-8 wherever they are stored or echoed, so an entry whose path bytes
are not text fails that check like any other structural failure — otherwise a listing
would encode it as a CBOR text string that is not text and the host would reject the
whole answer. A copy that does
not hold this store's header, or whose marker is absent because its program stopped
part-way, is not adopted at all; the other copy keeps serving every path it names.
If neither copy is recognizable the store simply reports no files and accepts new
transfers over the region.

## In-place overwrite, and what an abandoned rewrite costs

A rewrite overwrites in place; a file is never staged in a second copy of its run.
The publish rule — a file is readable only once its last block has arrived —
cannot be met by keeping the old bytes, because the erase that frees the sector
destroys them. The order is therefore:

1. at the first block, compute whether the transfer fits and take its run,
2. when the path already holds a published file, mark it absent in the catalog first —
   the first of that rewrite's two catalog writes; a fresh path has nothing to
   invalidate, so it makes no catalog write yet,
3. erase and program each block's sector, in place,
4. on the last block, mark the entry published at the declared size (a catalog write,
   the second for a rewrite and the only one for a fresh file).

The consequence is deliberate: **an abandoned rewrite leaves the path absent, not
restored.** A host that detaches part-way, or a power cut, publishes nothing and the
file's previous bytes are gone; the path answers `path-unknown` until the host puts
it again. In exchange, a published entry can never name erased bytes, which is the
failure that would otherwise be served as if it were content.

A transfer is abandoned when its host detaches, when a transfer starts at another
path, and when a new transfer starts (`offset` 0) at the same path. Abandonment
publishes nothing and releases the run and the catalog entry the transfer held.

Removing a path is not one of those three, so `fs.remove` leaves a transfer in
flight at that path alone. There is nothing for it to free: a transfer holds no
entry until its last block publishes one, and the path it is rewriting has no
published entry, so the removal finds none and writes nothing. That last block
publishes again, which re-creates the path; nothing earlier does, so a host that
removes a path it is rewriting sees an absent path until that block arrives, and a
readable file afterwards.

## Capacity, and fragmentation that is refused rather than repaired

Capacity is the fourteen data sectors: 57,344 bytes of runs, not 65,536. The fit is
decided **before** anything is destroyed — whether a contiguous run of the required
length is free and whether a catalog entry is free, counting the entry and the run
the path itself holds — so a refused put leaves the previously published file
readable and every sector as it was.

Freed space is never compacted. A transfer that cannot be given one contiguous run
is refused as `store-full` even when the free sectors added together would be
enough. With fourteen sectors and files of a few sectors that is rare, and the code
it avoids — moving live data between sectors with XIP off — is the code most likely
to lose a file. Removing files and putting them again is what reclaims space.

## A write that cannot be completed

A sector is written by one call, a **rewrite**: the device erases the sector and
programs it inside a single entry to its safe zone, and the store makes one attempt at
it and never retries. A block therefore costs one handshake, and a request costs three
at most: one data sector's, plus the two catalog writes that invalidate the path before
its bytes change and publish it once the last block arrived — a file put in a single
block over a path that already holds a published file is that worst case, while a fresh
file has no path to invalidate and costs two. A rewrite whose write is not completed is
answered immediately: nothing is published, the path
stays unreadable, and the answer is `store-full` with a message naming the operation —
a rewrite, and its address. Trying again would double the wait below for a sector that
is almost certainly not going to take the write, and the store cannot tell a program
that landed from one that did not, so it does not guess: a sector the device reports as
not completed leaves its path unpublished even when its bytes are in the flash.

A write fails in two ways. The address can lie outside `0x001EF000`–`0x001FEFFF`, and
the store refuses it itself before the device layer is called at all (that layer
checks again, as the last line of defence). Or the flash's safe zone can not be
entered: an erase stalls XIP for both cores, so each rewrite asks the SDK to stop core 1
and disable interrupts first, and that handshake is given 100 ms per phase. A
handshake is therefore bounded at 200 ms and a request at 600 ms — three of them —
which is deliberately less than the wire format's one-second exchange budget, because
a timeout is an answer too: the rewrites have to fit in the remaining 400 ms alongside
the answer. On the board they do, by the block times task 4.1 took — one data rewrite
costs 44–53 ms, a block that also publishes 83–87 ms, and the worst a request
can be, a single-block rewrite of a published path with all three rewrites, 126–133 ms
against the 1000 ms budget. A file that fills all fourteen sectors, 57,344 bytes, went
in as fourteen blocks in 687 ms end to end, so its slowest block was of the same order
as any other. The handshake bound is therefore not what a block waits on: the erase and
its sixteen page programs are most of it, and erase-ahead is not needed.

These are one board's numbers: DD8FF4B190955835, image
`v0.1.0-6-ga0d35d0-dirty`, that part alone. A different board or a different flash part
could be slower, and the bound above is what keeps a slower one inside the budget —
a block that overruns it is answered rather than left unanswered.

There is no separate protocol kind for a failed write. A host's next step after a
capacity fault and after a flash fault is the same, so the failure is answered
rather than published, and the message is what a developer reads: this firmware has
no diagnostic reader to publish a count to.

A `path-invalid` message is always well-formed text, because a CBOR text string that
is not UTF-8 makes a host reject the whole frame and the host would then see a decode
fault where the wire format promises `path-invalid`. So the message echoes a path
only as far as its bytes are well-formed UTF-8, cut on a character boundary and never
past the 128-byte limit, and marks the cut; a path with no such prefix is described
by its byte count instead of being echoed.

## Wear

Every catalog write begins with an erase of a catalog sector, and the writes alternate
between the two copies. What a transfer costs depends on what the path held:

| the put | catalog writes | erases of each copy |
| --- | --- | --- |
| a fresh path | one, the publish | one every second install |
| a path holding a published file | two, the invalidation and the publish | one per install |

So an install of ten fresh files erases each catalog copy about five times, and ten
rewrites of published files erase each copy about ten times, whatever the files'
sizes. The data sectors are erased once per block written into them, so rewriting a
file rewrites its run and a store that is filled once and read many times costs no
further erase at all.

That makes the two catalog sectors the wear hotspot, and the reason there are two:
with one copy, a torn write would lose every file rather than only the one being
published. The rated erase/rewrite endurance of the board's flash is what an
installation's wear is counted against; the arithmetic above says how much of it a
reinstall of the stored files spends.

## Recovery

Recovery is re-running the installer. The store does not repair a damaged catalog
and does not scan data sectors at boot, so an image on the board can only be made
whole by writing it again over the control link.

Two things do not interfere with stored files:

- reflashing the firmware with `picotool` writes only the image, which ends
  far below `0x101EF000`, and leaves the region as it was; a BOOTSEL drag-and-drop
  writes the image and the erratum sector at `0x001FF000`–`0x001FFFFF`, which is
  above the region;
- a file is only ever removed by `fs.remove` or by the path's own rewrite, both of
  which the host asked for.

Rolling back to an image that does not read the catalog leaves it in place, unread
and untouched, until an image that reads it is flashed again.
