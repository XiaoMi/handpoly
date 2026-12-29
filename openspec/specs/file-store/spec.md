# file-store Specification

## Purpose
Hold the files the control link transfers in the reserved 64 KB flash region, so a
host can put, read, list and delete a file by path and know what a board holds —
without the host knowing anything about flash.

## Requirements

### Requirement: Two catalog sectors, fourteen data sectors

The first two 4 KB sectors of the reserved 64 KB data region defined by
`flash-layout` (`[DATA_BASE, DATA_BASE + 8 KB)`, which is
`0x001EF000`–`0x001F0FFF` on 2 MB `hand_rp2354b`) SHALL hold the two catalog
copies and no file bytes. The remaining fourteen 4 KB sectors
(`[DATA_BASE + 8 KB, DATA_END)`, `0x001F1000`–`0x001FEFFF` on `hand_rp2354b`)
SHALL hold file bytes, giving 57,344 bytes of file capacity. No other flash
address SHALL be written by the store.

#### Scenario: File bytes never land in a catalog sector

- **WHEN** a host puts a file and the store writes its bytes
- **THEN** every programmed file byte is at or above `DATA_BASE + 8 KB` and
  below `DATA_END` (`0x001F1000`–`0x001FEFFF` on `hand_rp2354b`), and the only
  catalog writes are the one or two the transfer needs

#### Scenario: Capacity is the fourteen data sectors

- **WHEN** the store reports that a transfer does not fit
- **THEN** the bound it applied is 57,344 bytes of runs, not 65,536

### Requirement: A file occupies a contiguous run

A file SHALL occupy `ceil(size / 4096)` consecutive data sectors, and the block a
transfer carries at `offset` SHALL be written to the run's sector `offset / 4096`.
A file of size zero SHALL occupy no data sector.

#### Scenario: A block maps to one sector

- **WHEN** a host puts an 8000-byte file and sends its second block at `offset` 4096
- **THEN** that block's 3904 bytes are programmed into the run's second sector

#### Scenario: An empty file costs no data sector

- **WHEN** a host puts a file of size zero
- **THEN** it becomes readable, reports size zero, and no data sector is erased or programmed

### Requirement: The catalog alone decides what is readable

Each catalog entry SHALL carry the path, the run's first sector, the sector count,
the size and whether it is published. A path SHALL be readable only when its entry
is published; bytes present in a data sector SHALL NOT make a file readable.

#### Scenario: Publication is the catalog write

- **WHEN** a transfer's last block has been programmed and the entry is marked published
- **THEN** the path becomes readable with the size the transfer declared

#### Scenario: Bytes without a published entry are invisible

- **WHEN** a data sector holds bytes that a catalog entry no longer names
- **THEN** no path serves them, and the space is free for a later transfer

### Requirement: A rewrite invalidates the path before it writes

At the first block of a transfer, the store SHALL make the path unreadable before
erasing or programming any sector of the new content, so no published entry can ever
name erased bytes. The store SHALL overwrite in place: a file is not staged in a
second copy of its run.

#### Scenario: A path is absent while it is being rewritten

- **WHEN** a host has sent two of a rewrite's five blocks and asks `fs.get` for that path
- **THEN** the answer is `path-unknown`, not the bytes the file held before the rewrite

#### Scenario: A power cut never publishes erased bytes

- **WHEN** power is lost at any point between the first block and the last
- **THEN** the booted board serves either the state before the rewrite or no file at that path, never a published size over erased bytes

### Requirement: An abandoned rewrite leaves the path absent

A transfer SHALL be abandoned when its host detaches, when a transfer starts at
another path, or when a new transfer starts at the same path. An abandoned
transfer SHALL publish nothing, SHALL release the run it was given and the catalog
entry it held, and SHALL leave the path with no readable file.

#### Scenario: A detach discards the rewrite

- **WHEN** a host closes the port part-way through rewriting a path that held a published file
- **THEN** the path answers `path-unknown`, and its old bytes are not restored

#### Scenario: The run is free after an abandonment

- **WHEN** an abandoned transfer's path is put again with a size that fits the freed run
- **THEN** the transfer proceeds, because abandonment freed the run

### Requirement: Capacity is decided before anything is destroyed

The store SHALL decide whether a transfer fits before it invalidates the path —
whether a contiguous run of the required length is free and whether a catalog entry
is free, counting the entry the path itself holds — and SHALL refuse a transfer that does not fit by answering `store-full`. A refused
transfer SHALL leave the previously published file readable and every sector as
it was.

#### Scenario: A refused put preserves the file

- **WHEN** a host puts a 40,000-byte file and the store cannot give it a ten-sector run
- **THEN** the answer is `store-full`, and `fs.get` for that path still returns the file it held

#### Scenario: A fit is accepted and then rewritten in place

- **WHEN** a host puts a file whose run fits after the path's own run is released
- **THEN** the transfer is accepted and its blocks are written into one contiguous run

### Requirement: Freed space is not compacted

The store SHALL NOT move published bytes to make room. A transfer that cannot be
given a contiguous run SHALL be refused as `store-full` even when the free sectors
added together would be enough.

#### Scenario: Fragmentation is refused, not repaired

- **WHEN** two files of two sectors have been removed and a host puts a file that needs four contiguous sectors from a region whose free sectors are those two separate runs
- **THEN** the answer is `store-full`, and no published byte moved

### Requirement: The catalog is the whole recoverable state

The store SHALL take its state at boot from the catalog sectors alone, without
scanning data sectors and without repairing or erasing anything during boot. It SHALL
adopt a copy only when the completeness marker in that copy's last programmed bytes is
present, and SHALL prefer the adopted copy with the higher sequence, so a program that
stopped early is never adopted.

#### Scenario: Boot after a torn write

- **WHEN** the board boots after power was lost during a catalog write
- **THEN** each path is either readable at its declared size or absent, boot performs
  no erase, and no data sector is read while booting

#### Scenario: A copy whose program stopped early is not adopted

- **WHEN** a catalog write is interrupted part-way through its sector
- **THEN** that copy's marker is absent, it is not adopted, and the other copy serves every path it names with its published bytes

#### Scenario: A named copy survives a catalog write that fails

- **WHEN** power is lost while one catalog copy is being erased or programmed
- **THEN** the other copy is still whole, and every path it names keeps its published bytes

#### Scenario: A damaged catalog refuses rather than guesses

- **WHEN** neither catalog copy holds a recognizable layout
- **THEN** the store reports no files, accepts new transfers over the region, and no read serves bytes from a run it cannot account for

### Requirement: A write that cannot be completed publishes nothing

A sector rewrite the device layer reports as not completed SHALL leave the path
unreadable and SHALL NOT publish. The answer's kind SHALL be `store-full`, the only
kind the wire format defines for a store that cannot take the file, and its free-text
message SHALL name the operation and the address.

#### Scenario: A block whose write fails leaves no file

- **WHEN** a block's sector rewrite cannot be completed
- **THEN** the answer is `store-full` with a message naming the address, and the path is absent rather than readable with partial content

#### Scenario: The store does not guess whether the bytes landed

- **WHEN** the device layer records the rewrite and still reports the block as not completed
- **THEN** the path stays unpublished, because the store cannot tell a program that landed from one that did not

#### Scenario: An address outside the region is never written

- **WHEN** a block's sector address computes outside the reserved 64 KB data
  region (`[DATA_BASE, DATA_END)`, `0x001EF000`–`0x001FEFFF` on `hand_rp2354b`)
- **THEN** the store refuses it itself, no sector rewrite is issued for it, and the answer is `store-full`

#### Scenario: The link survives a failed write

- **WHEN** a failed write's answer has been written
- **THEN** the next request on the same session is answered normally

### Requirement: A sector rewrite costs one handshake

The store SHALL rewrite a sector — its erase and its program — inside one entry to the
device layer's safe zone, SHALL make one attempt at it, and SHALL NOT retry. A request
SHALL cost at most three sector rewrites: one data sector, plus the catalog writes that
invalidate a path before its bytes change and publish it once the last block arrived.

#### Scenario: One call covers a sector's erase and program

- **WHEN** a block rewrites a data sector
- **THEN** the device layer records one call for it, which performed both the erase and the program

#### Scenario: A request costs three rewrites at most

- **WHEN** a file is put in a single block to a path that already holds a published file, so the request invalidates, writes and publishes
- **THEN** the device layer records exactly three calls: two to the catalog and one to the data sector, which is the most any request costs

#### Scenario: A timed-out rewrite does not try again

- **WHEN** a safe-zone phase is not acknowledged within its bound
- **THEN** that sector's rewrite is abandoned after that one attempt, and no second handshake is started

### Requirement: A listing is ordered and complete for this store

`fs.list` SHALL report published entries sorted by path bytes ascending, filtered
by the request's prefix compared as a byte prefix. This store's sixteen-entry
ceiling and the wire format's 128-byte paths SHALL always fit one frame, so every
published entry SHALL appear in one answer.

#### Scenario: Every file appears, in byte order

- **WHEN** the store holds its sixteen-entry maximum of published files with 128-byte paths and a host lists with no prefix
- **THEN** one answer carries all of them, sorted by path bytes ascending

#### Scenario: An unpublished path is not listed

- **WHEN** a rewrite is in flight and a host lists the paths
- **THEN** the path being rewritten does not appear

### Requirement: Removal frees the run and the entry

`fs.remove` SHALL free the run and the catalog entry the published file holds, SHALL
succeed whether or not the path holds a published file, SHALL NOT touch a transfer in
flight at that path, and SHALL leave other paths untouched.

#### Scenario: A removed file's space is reusable

- **WHEN** a host removes a two-sector file and then puts a file that needs those two sectors
- **THEN** the second transfer is accepted

#### Scenario: Removing a path being rewritten leaves the transfer alone

- **WHEN** a host removes a path whose transfer has not published, and then sends that transfer's last block
- **THEN** the removal wrote nothing, and that last block publishes the file

#### Scenario: Removing an absent path changes nothing

- **WHEN** a host removes a path that holds no file, or one whose rewrite was abandoned
- **THEN** the request succeeds and no other path's readability changes

### Requirement: The store does not judge content

The store SHALL NOT hash, checksum, compare or otherwise inspect file content. It
SHALL write the bytes a block carries and return the bytes a read asks for.

#### Scenario: Content is never read back to judge it

- **WHEN** a host puts blocks whose content is arbitrary bytes
- **THEN** the fake block device records no read of a data sector during the put or
  its publication, and the bytes a later read returns are the bytes that were sent
