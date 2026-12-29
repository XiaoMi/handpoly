# Design

## Context

See `proposal.md` — Why. What the code and the vendored stack actually do:

- `port/tusb_config.h` sets `CFG_TUD_CDC_EP_BUFSIZE` to 256 with a comment that chose
  it for throughput: "256 is the verified upper bound: a larger endpoint buffer than
  the RX FIFO breaks input silently, and smaller costs throughput".
- TinyUSB posts one OUT transfer of exactly that size
  (`cdc_device.c:110`), and only moves bytes into the receive FIFO when the transfer
  **completes** (`cdc_device.c:465`, inside `cdcd_xfer_cb`).
- A bulk OUT transfer completes when its length is reached or a short packet arrives.
  So a run of full 64-byte packets that stops before 256 bytes leaves its bytes in the
  endpoint buffer, invisible to `tud_cdc_n_available()`. Measured on the board: 64,
  128 and 192 stall; 63, 65, 127, 129, 191 and 193 answer; 256 would complete.
- The rule generalises to any frame length whose remainder modulo 256 is 64, 128 or
  192, which is most frame sizes a 4096-byte block produces.

## Goals / Non-Goals

**Goals:**

- A frame is answered on its last byte, whatever its length.
- The configuration that makes that true cannot be silently undone by a later edit.
- The throughput the old comment protected is a measured number, not an argument.

**Non-Goals:**

- Any change to the wire format, the ring, or the host repository. The define does bound
the device-to-host direction as well, so that direction shrinks with it; task 2.4 measures
both directions rather than pretending only one moves.
- A general USB throughput project: the same packet-per-transfer shape applies to both
  CDC instances, and the cost is measured rather than optimised away.

## Decisions

### One packet per transfer, because the alternative is a protocol the host must know

A transfer that spans several packets needs a terminator the device can see: a short
packet or a zero-length one. The wire format's client writes a frame and waits, and
serial APIs have no way to append a zero-length packet, so requiring one would put a
USB detail into the protocol and break every other host. Making the transfer one
packet removes the question instead: every packet completes, so the tail is never
stranded. Rejected alternatives: patching the vendored TinyUSB (a submodule edit that
the next submodule update silently reverts); keeping 256 and polling for partial
counts (`tud_cdc_n_available()` counts what already completed, so the bytes are not
reachable at all); asking the host to send a zero-length packet (above).

### The size is the full-speed packet, and the FIFO stays where it is

The device runs full speed, where the packet size is 64 bytes, so the transfer size
becomes 64. The receive FIFO keeps its 256 bytes: it is the buffer the io task drains —
and its per-round drain, 32 reads of the transfer size, covers the whole FIFO — so
shrinking it would cost buffering rather than latency. The configuration
comment that argued for 256 is replaced: it was the cause of the stall, not a bound
the fix must respect, and the larger-than-FIFO hazard it warns about is a different
failure (`EP_BUFSIZE` greater than `CFG_TUD_CDC_RX_BUFSIZE`).

### A host test pins the relationship, because the firmware cannot report on itself

The fix is a configuration value, so the way to keep it is a host test that includes
`port/tusb_config.h` — it holds only defines and no SDK headers — and asserts the
transfer size equals the full-speed packet and does not exceed either FIFO. Reverting
the value then fails the suite instead of waiting for the next bench run. The pairing
that matters — the transfer size against the endpoint's own maximum packet size — is
also asserted where the descriptor lives, in `port/usb.c`, so raising the endpoint's
packet size without this define fails the build rather than leaving the host pin green.
The end-to-end behavior stays a bench observation: the host test can see the numbers,
only the board can see the frame answered.

## Risks / Trade-offs

- [Per-packet completion costs a callback per 64 bytes, in both directions] → Measured on
  the bench before and after, for a maximally sized put and a 4096-byte get, and recorded
  in the comment that carries the claim. The measured cost lands on the device-to-host
  direction, and the io task's read size moves with this same define rather than beside
  it, so the only separate lever on the inbound path is the ring's capacity; the outbound
  path has no lever but this define.
- [Both CDC instances share the define] → The REPL moves the same way; it is a text
  stream, and task 2.5 observes that it still answers.
- [A zero-length OUT packet from a host would complete an empty transfer] → It
  delivers zero bytes and changes nothing; the ring already ignores empty runs.

## Migration Plan

No data or protocol migration: the wire format and the ring are untouched. A board
flashed with this image answers frames of any length; a board without it still stalls
on the aligned lengths. Rolling back restores the stall, which is why the host check
exists.

## Open Questions

- None: the mechanisms are read from the vendored source, and the numbers come from
  the bench tasks rather than from an argument.
