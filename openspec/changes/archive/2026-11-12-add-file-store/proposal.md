# Proposal

## Why

The `hand` repository's `control-link` capability now specifies four file-transfer
methods (`fs.put`, `fs.get`, `fs.list`, `fs.remove`) and the frame ceiling that
makes one 4096-byte block fit one frame. This firmware answers `unsupported-method`
to all four, so no path can put a byte into a board — not through the control link
and not through the REPL, whose `os`/VFS is compiled out.

The 64 KB flash region at `0x001EF000`–`0x001FEFFF` has been reserved for exactly
this since `reserve-flash-data-partition`, and nothing writes it. Implementing the
contract gives the board a place to hold what `device setup` will install, without
the host having to understand flash.

## What Changes

- Add the four `fs.*` methods to the control-link dispatch, with the parameter
  validation, published/incomplete distinction, and error kinds the wire format
  defines.
- Add a store over the 64 KB data region: one catalog sector and 15 data
  sectors, a file occupying a contiguous run, and a file becoming readable only
  when its last block arrives.
- Overwrite a file **in place**, not into a second copy: two copies would halve
  the region's usable capacity to roughly 30 KB, and the region is small by design.
  A rewrite makes the path unreadable from its first block until it publishes, and
  an abandoned rewrite leaves the path absent rather than restoring the old bytes.
- Replace the `flash-layout` requirement that forbids the firmware from writing
  the data region with the narrower rule that only the store writes it, inside the
  region.
- Add the flash rewrite path: `hardware_flash` and `pico_flash`, the
  second core quiesced during an erase, and no XIP read of the region while it is
  being written.

## Capabilities

### New Capabilities
- `file-store`: how the 64 KB data region is laid out, how a file gets a run of
  sectors and loses it, what a host can observe while a transfer is in flight,
  what a power cut can leave behind, and what the store refuses. Owns the
  durability and capacity rules; does not own the wire format.

### Modified Capabilities
- `flash-layout`: the requirement "the firmware writes nothing into the data
  region" becomes "only the store writes the data region, and only inside it".
  The image region, the erratum sector and the reflash rules are unchanged.
- `control-link-protocol`: the method set gains the four file methods, with their
  dispatch order, the kinds they answer with, the output-arena bound on a reply
  and the requirement that a reply still arrives inside the exchange budget.

## Impact

- `port/ctl_proto.c` — dispatch and four method handlers, including the params
  subset they accept; `port/ctl_proto.h` if the handler table's shape changes.
- New `port/file_store.c` / `.h` — catalog, run allocation, publication; host-testable
  over a block-device interface the way `port/ctl_link.c` is testable over bytes.
- New `port/store_flash.c` / `.h` — the sector-rewrite and read boundary over
  `hardware_flash`, and the second-core quiesce around a rewrite.
- `src/main.c`'s `hand_vm_main()` — one line, first: the second core registers
  itself as a core core 0 may stop, or an erase cannot safely stop it. No flash
  access happens on that core, and `port/core1.c` is not modified.
- `src/main.c` — the io task calls the store instead of answering
  `unsupported-method`.
- `CMakeLists.txt` — `hardware_flash`, `pico_flash`; the 2 MB `PICO_FLASH_SIZE_BYTES`
  already set for the bounds check now covers the region the store uses.
- `tools/test_port.sh` and `tools/test_ctl_proto.c` — a fake block device that
  records every rewrite and read and returns success or failure on demand, so
  the store's failure, publication and no-inspection rules are testable on the host; `tools/test_file_store.c` for the store itself.
- No host repository change: the client side already ships in `crates/control-link`.
