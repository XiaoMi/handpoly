# Proposal

## Why

The control link has a transport and a frame format but no consumer: bytes the
host writes are buffered by `hand_ctl_read()` and no caller ever empties the
buffer, so a host that speaks the version-0 protocol gets silence. Until the
firmware decodes a frame, validates the envelope and answers `ping`, neither end
of the contract has been proven against the other on real hardware.

## What Changes

- New firmware module that consumes the control link's received bytes: delimiter
  framing across calls, COBS decode, one CBOR item from the codec's permitted
  subset, envelope validation, dispatch, response encoding, COBS encode, and one
  whole-frame `hand_ctl_emit()` per answer.
- The version-0 method set is implemented as far as it exists: `ping` answered
  with `protocol`, `firmware`, `hw_id`, `uptime` and `mp_runtime.heartbeat`.
- The three error kinds are produced: `unsupported-method` (echoing the request
  `id`, `diag` included), `invalid-params` (a `params` that is not a map, with the
  message the contract pins, or a missing/non-text `method` behind a usable `id`)
  and `malformed-frame` (`id` 0: a frame that fails its unstuffing, a decoder
  rejection, an oversize frame, a payload that is not a permitted CBOR map, a
  missing or unusable `id`, a repeated key in the envelope or `params` map, and a
  gap left by the transport's own dropping).
- Answering happens entirely in core 0's io task, so a stalled core 1 still gets
  an answer; `mp_runtime.heartbeat` is how a host sees that core 1 is stuck.
- The io task drains the received ring and supplies the encoder's inputs, so
  every value a response carries arrives as a parameter and the encoding path
  itself calls no pico API.
- New host test that compares the firmware's own encoder to the canonical vectors
  in the `hand` repository, read in place, plus the behavioural error and
  ordering cases.

Not in this change: no `reset` method, no event of any kind (version 0 has
none), no board or USB access in the tests, no copy or snapshot of the `hand`
specification or its fixtures.

## Capabilities

### New Capabilities

- `control-link-protocol`: the firmware side of the version-0 message protocol —
  which received bytes become one request, what the firmware answers, in what
  order, how a bad frame or an unknown method is reported, and that the answer
  does not depend on core 1. The wire format and its byte vectors stay owned by
  the `hand` repository and are referenced, never restated.

### Modified Capabilities

None. `control-link-transport` keeps owning buffering and whole-output
serialization; this change is its first consumer, not a change to it.

## Impact

- New: `port/ctl_proto.c`, `port/ctl_proto.h`, `tools/test_ctl_proto.c`.
- Edited: `src/main.c` (io-task drain and the adapter that fills the encoder's
  inputs), `CMakeLists.txt` (the new source), `port/usb.h` (comments that this
  change makes false), `tools/test_port.sh` (one new host-test block).
- RAM: one static 4096-byte frame buffer, one static 4096-byte output buffer, an
  18 KB duplicate-key table and the codec contexts, all core-0 only — measured 27.4 KB
  of `.bss` and 11.9 KB of `.text`, RAM 49.16 % and flash 14.97 % of the 2 MB part; no
  allocation, no change to the transport's arenas.
- First caller of `hand_ctl_read()`; first caller of `hand_ctl_emit()` outside
  tests, so that symbol stops being collected by `--gc-sections`.
- The behavioural contract lives in the `hand` repository's `control-link`
  capability; this firmware's tests read its fixtures from
  `openspec/fixtures/control-link/` in place.
