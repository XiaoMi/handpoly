# Proposal

## Why

A request frame whose length, both delimiters included, is not a multiple of the
TinyUSB endpoint transfer size but *is* a multiple of the 64-byte packet size is not
answered at all until one more byte arrives. The bench found it while exercising the
file store: a 64-, 128- and 192-byte frame stalls, while 63, 65, 127, 129, 191 and 193
are answered. A host driver that writes one frame and waits — which is what the wire
format's one-outstanding-request rule invites — sees a timeout, and any frame length
with a full-packet tail can hit it.

## What Changes

- Make one USB OUT transfer hold exactly one full-speed packet, so every packet that
  arrives completes a transfer and is handed to the link's ring without waiting for
  the next one.
- State the rule in the transport spec: a packet's bytes are readable as soon as the
  packet arrives, whatever its position in the frame.
- Replace the configuration's current justification, which chose the larger transfer
  size for throughput and thereby caused the stall, with the reason the smaller transfer
  size is required and its measured cost.
- Record the cost on the bench: a maximally sized put's throughput before and after.

## Capabilities

### New Capabilities
None: this repairs a behavior the transport spec already implies but does not state.

### Modified Capabilities
- `control-link-transport`: the received-byte path gains a requirement that a packet
  is delivered to the ring when it arrives, with the frame lengths that used to stall
  named as the scenarios.

## Impact

- `port/tusb_config.h` — the endpoint transfer size, and the comment that currently
  argues for 256 bytes.
- `tools/test_usb_config.c` (new) and `tools/test_port.sh` — a host check of the
  configuration relationship the fix depends on.
- `port/usb.c` — one static assertion pairing the transfer size with the endpoint's
  declared maximum packet size, beside the existing MPS assertion.
- `port/tusb_config.h`'s comment — which today cites `docs/dual-core.md`, a file this
  repository does not have, and claims a throughput cost it never measured.
- No wire-format change, no host-repository change: the frames, the methods and the
  declared ceiling are untouched.
