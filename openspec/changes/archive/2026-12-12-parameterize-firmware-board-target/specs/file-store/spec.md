# Spec Delta

## MODIFIED Requirements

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
