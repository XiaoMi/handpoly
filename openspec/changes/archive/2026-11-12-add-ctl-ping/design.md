# Design

## Context

See `proposal.md` — Why. The pieces that constrain the shape:

- `port/ctl_link.c` buffers up to 4096 received bytes and queues whole outputs;
  `port/usb.c` is the only translation unit that touches `tud_*`, and it exposes
  `hand_ctl_read()` / `hand_ctl_emit()` with no pico or TinyUSB type in the
  signature (`port/usb.h`). Neither has a caller outside tests today.
- Core 0's io task (`src/main.c`) already loops over `hand_ctl_poll()` and
  `hand_stdio_bridge_pump()`; it is the only place that may read the control
  link. Core 1 runs MicroPython and must not be entered from there.
- QCBOR v1.6.1 is vendored and built with the four defines that pin the accepted
  subset (`cmake/qcbor.cmake`), so the protocol can decode and encode without new
  dependencies.
- The wire format and its byte vectors belong to the `hand` repository; this
  design never describes them beyond what it takes to consume them.

## Goals / Non-Goals

Goals: one consumer of the received bytes, v0 envelope handling, `ping` answered
from core 0, all three error kinds, and a host test that compares the firmware's
own encoder to `hand`'s vectors byte for byte.

Non-Goals: the `reset` method, events (v0 has none), chunked transfer, any change
to the transport, and any change to `hand`.

## Decisions

**D1 — a pure protocol module plus a thin adapter, not protocol code in `usb.c`.**
`port/ctl_proto.{c,h}` includes no pico or TinyUSB header; every value a response
carries arrives in one struct (`firmware`, `hw_id`, `uptime_ms`, `heartbeat`).
The adapter that fills it from `hand_fw_version()`, `hand_usb_serial_string()`,
`time_us_64()/1000` and `hand_core1_heartbeat()` lives in core 0's io task in
`src/main.c`. Alternative rejected: reading those inside the encoder — it would
make byte-exactness on the host impossible, which is the whole point of the test.

**D2 — `hand_ctl_emit()` is the write path; the host test fakes it.**
`ctl_proto.c` calls `hand_ctl_emit()` once per response, which is exactly the
whole-output guarantee the transport already gives; the host test links a fake
that records frames in order. Alternative rejected: a callback or a returned
frame — an extra indirection that buys nothing, since `port/usb.h` is already
free of SDK types.

**D3 — static buffers, no allocation, core 0 only.**
One 4096-byte frame buffer (COBS payload accumulated, then decoded in place — the
decoded form is never longer than the encoded one) and one 4096-byte output
buffer (CBOR item, then COBS-encoded in place into the frame). Both are file-scope
statics in `ctl_proto.c`, and so are the QCBOR decode context and encode context:
the io task's stack is 4 KB total (`CORE0_TASK_STACK_WORDS`), and a QCBOR decode
context there would be a large fraction of it. Single-threaded by construction —
only the io task calls in.

**D4 — an oversize frame is one answer, not one per fragment.**
A frame whose bytes would pass the 4096-byte limit — delimiters included, so a
4094-byte enclosed payload is the largest accepted — sets a discarding flag, and
every byte until the next delimiter is dropped; the single `malformed-frame` answer is
emitted when that delimiter arrives. Alternative rejected: answering as soon as
the limit is crossed — it would answer a fragment of a frame whose delimiter has
not arrived, and a host retrying would get a second answer for the same frame.

**D5 — a gap left by the transport damages one stretch, and one answer covers it.**
The transport drops received bytes when its ring is full and counts them
(`hand_ctl_input_drops()`), keeping the oldest bytes: what arrived is intact, and
what is missing is the tail of whatever the host had queued. The counter is not
positional, so the firmware uses it as a trigger, not as an address: the retained
bytes are decoded normally, and when the drain runs dry with the counter advanced
the firmware answers `malformed-frame` with `id` 0 once — unless a discard is
already running, in which case that discard's answer covers the stretch — drops the
partial frame if one is open, discards arriving bytes up to the next delimiter and
resynchronises there. The discard is the episode boundary, not the counter: one
damaged stretch of stream gets one answer, whether the trigger arrived before the
discard began, during it, or after the oversize flag was already set.

**D6 — duplicate keys are rejected in every map the firmware walks.**
The wire format forbids a repeated key in a payload map, so every map this
version defines — the envelope and `params` — is checked for one; a map inside the
value of an undefined member is not walked, because this version gives that member
no meaning. QCBOR's spiffy helpers reject a repeat of the
label they fetch (`QCBOR_ERR_DUPLICATE_LABEL`), which covers `id`, `method` and
`params` for free; an unknown label needs its own check. That check is a small
open-addressed table, one 64-bit key and one kind byte per slot: text and byte labels
are stored as an offset and length into the frame buffer (the bytes are already in
memory, so nothing is copied) and integer labels as their value with the kind kept
apart, because CBOR's `-1` and its largest unsigned value share their bits. The table
holds 2048 slots, more than the 2046 labels a 4096-byte frame can hold, so probing
always ends on a free slot. Cost is one hash and a few probes per key, not the
quadratic scan a hostile map would otherwise buy, and the table is cleared per map
rather than per frame. Alternative rejected: fetching only the three known labels
and ignoring repeats of the rest — the wire format's rule is unqualified, and the
answer would then depend on a key the firmware claims to ignore.

**D7 — the method set is a table with one row.** `ping` is a row of
`{name, handler}`; an unmatched name answers `unsupported-method`, which makes
`diag` and every future v0 method a data change rather than a branch change.

**D8 — the error messages the contract does not pin are ours and stable.**
`unsupported-method` answers `method: unsupported`; `malformed-frame` answers
`frame: malformed`; an `invalid-params` for a missing or non-text `method` answers
`method: expected a text string`. Only the `params` message is pinned by the
contract (`params: expected a map`), and it is copied byte for byte. Pinning ours
in the host test keeps an accidental change from reaching a host unremarked.

**D9 — the host test reads `hand`'s fixtures in place.** The path comes from
`HAND_REPO` (default `<repo>/../hand`), and a missing fixtures directory fails the
test with that path in the message instead of skipping: a skipped byte check is
how a wrong packet-size expectation lived in `tools/test_dap.py` unnoticed.

**D10 — the firmware encodes responses only.** The canonical request vector is
a decoder fixture for this side: a board never sends a request, so there is no
request encoder to compare against `ping.req.bin`. The encoder is pinned by
`pong.res.bin` and `error.res.bin`, the two shapes a board does send.

**D11 — the checks have one order.** Unstuff and decode, then reject a repeated key,
then require a usable `id`, then interpret `method` and `params`: everything that
can make the answer uncorrelatable is decided before anything that could make it a
parameter error, so no frame has two possible answers. The spec states the same
order, which is why the wrong-type and `params` rules are written as applying only
to a payload that passed the earlier checks.

**D12 — the codec's nesting cap is a frame limit, not an ignored member.**
QCBOR accepts at most 15 levels of nesting (`QCBOR_MAX_ARRAY_NESTING`), and the spiffy
lookup that finds `id`, `method` and `params` traverses every member's value. A request
that buries a deeper structure inside a member this version gives no meaning to therefore
fails to decode instead of having that member ignored. That is the intended reading of the
two rules that meet here: the payload must be one data item of the permitted subset before
any key is interpreted, so a payload the codec cannot traverse is a `malformed-frame`, and
"an undefined key is ignored" applies to payloads that decode. The cap is documented here
rather than raised, because it bounds the io task's stack use on a frame a host chooses.
It is also a narrowing this firmware makes on its own: the wire format's subset permits
nesting of any depth, so the limit belongs in the protocol layer of the `hand` repository,
which should bind it once for both ends; until it does, the firmware records the limit it
enforces and answers a deeper payload with a malformed frame rather than pretending to
have read it.

## Risks / Trade-offs

- [Two 4 KB frame/output buffers, an 18 KB duplicate-key table and the codec
  contexts add 27.4 KB of `.bss` and 11.9 KB of `.text`, and QCBOR's encoder and decoder
  are linked for the first time] → measured on the built image: RAM 230368 -> 257728 B
  (49.16 % of SRAM) and flash 301640 -> 313960 B (14.97 % of the 2 MB part); the flash
  region grows 12320 B because `.rodata`'s 392 B are part of it and not of `.text`.
  Nothing here grows with traffic; the table is sized by the frame limit, not by the
  host.
- [A response that does not fit the transport's arena is dropped as a whole] →
  the largest v0 answer is a ping result of ~113 bytes; a future method that
  cannot fit must use the chunked mechanism of a later version, as the wire
  format requires.
- [The adapter samples `uptime_ms` and `heartbeat` per round, not per frame] →
  two requests answered in one round report the same instant; the contract asks
  for milliseconds since reset, not for per-request precision.
- [A hostile map of thousands of keys is walked key by key, not scanned
  quadratically] → the payload is traversed twice per frame, both times linearly, and a
  frame is bounded at 4 KB.
- [`control-link-transport`'s clause "while that format has no firmware
  implementation, the firmware SHALL write nothing" becomes vacuous] → its first
  sentence (nothing outside a frame) is what this change now satisfies, and the
  diagnostic-sample scenario still holds; no delta is needed.

## Migration Plan

None: the firmware starts answering where it previously stayed silent, and a host
that does not speak the protocol sees only that its writes are consumed and
discarded as malformed frames.

## Open Questions

None that would change the specs, the approach or the task breakdown.
