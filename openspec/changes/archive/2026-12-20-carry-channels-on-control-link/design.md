# Design

## Context

See proposal.md — Why, and `rebuild-channel-model` for the declaration and the
channel table this change builds on. The current state that shapes the approach:

- The control link is request/response: one response per request, no event, a
  `ping` carrying `protocol` `1`, 4608-byte COBS + CBOR frames compared byte for
  byte against canonical vectors on both ends.
- The host session is one blocking worker thread per board with a single turn
  queue (`control/mod.rs`), so per-board serialization is structural. `Link`'s
  reader loop discards any frame that is not the answer to the outstanding
  request and counts it.
- Firmware answers from core 0's io task under "bounded service": outputs are
  queued whole or refused whole (`ctl_link.h`), and the round already pumps USB,
  the REPL bridge, the control link's input and the DAP worker notification.
- The DUT UART is the only UART peripheral the firmware drives: UART0 on
  GPIO16/17, its coding taken from CDC line-coding requests
  (`swd_uart_bridge.c`, `swd_uart_hw_rp2350.c`). RP2350 has two PL011s, so UART1
  is free on both boards. The USB descriptor uses 11 of 16 endpoints;
  `CFG_TUD_CDC` is 3.
- `machine.Pin`'s whitelist is `gpio_count` minus rails, muxes and
  `reserved_pins` (`hand_ctrl.c`).

## Goals / Non-Goals

**Goals:**

- A `control` endpoint with the same capture lifecycle as a `usb` one, the
  endpoint choosing only the source: an OS port or a stream.
- Stream traffic on the control link that keeps every existing bounded-service
  and one-whole-frame guarantee.
- The stream path exercised on hardware, so the scheduling behaviour is measured
  here rather than in the change that adds the package logic.

**Non-Goals:**

- A transport other than `uart`: the record frame kind exists, no source produces
  it.
- A product-document carrier, the type-`3` package section or `refused`:
  `instantiate-board-carriers`.
- A PIO UART, more than one control-endpoint channel per board, or any change to
  the USB descriptor and `CFG_TUD_CDC`.
- A protocol bump: version `1` has not shipped.

## Decisions

### D1 — Stream frames are events, not answers to a poll

The board emits `stream.data`/`stream.record` frames with no `id` whenever a
stream's buffer holds bytes. The alternative — the host polling with a request
per read — spends a request per frame and queues behind an `fs.put`; an event
costs one frame per unit of data and needs no request. `Link`'s reader therefore
returns what it saw (`Response(id)` | `Stream(frame)` | ignored) instead of
blocking for a response only, and hands stream frames to a `StreamSink` it holds.

### D2 — The host routes in the reader and keeps the turn queue for requests

The session's reader thread decodes every frame: a response completes the
waiting turn by `id`; a stream frame is pushed to the stream's channel ring. The
single turn queue is unchanged for requests, so an `fs.put` in flight never
delays a frame's delivery; `open`/`close`/`configure`/`write` are turns served
on that queue like any other request. The alternative — a second thread writing
requests — would race the id allocator and the one-write-at-a-time link.

### D3 — The firmware interleaves whole frames under a byte quota

Per io-task round, `ctl_link.c` offers the output arena to a pending response and
to a pending stream frame alternately, one whole frame each, until a byte quota
is reached; a response keeps priority when both are pending and only one fits.
This keeps "a response within the exchange budget" and "capture continues during
a transfer" without a second queue or a priority scheme. A stream frame is built
from its buffer only when the arena can take it whole; otherwise it waits a round.

### D4 — One static buffer per stream, dropped when full

A stream's buffer is a fixed array sized at build time, one per control-endpoint
channel in the table, so RAM is bounded by the table and nothing is allocated at
run time. A full buffer drops what does not fit, uncounted, as the spec says.
The UART receive side moves bytes from the PL011 FIFO into that buffer under
interrupt; the io task drains it into frames.

### D5 — The DUT UART pump becomes a per-channel instance

The `hand_uart_hw_*` seam takes the instance and pins from the channel entry
(`uart_get_index`, the entry's `tx`/`rx`, `GPIO_FUNC_UART`), and
`swd_uart_bridge.c` exposes a per-channel pump. The DUT channel keeps its CDC
line-coding store; a control-endpoint channel's coding store is fed by
`stream.configure` instead, with the same "disable, program, enable without
waiting" format change. `stream.write` pushes bytes to the PL011 FIFO and reports
how many it took; the rest is not queued.

### D6 — `pico2` declares one control-endpoint UART for this change

The firmware has no host test suite, so a stream path with no source could not
be measured until `instantiate-board-carriers` lands. The `pico2` table declares
`uart:0` (UART1, `tx` GPIO4, `rx` GPIO5 — pins the board reserves for nothing),
and the board run measures the interleaving with real bytes. The entry is
specified as its own requirement so the next change can remove it cleanly: with
two PL011s and UART0 taken by `swd:0`, a build-time entry would leave no instance
for a carrier. `hand_rp2354b` declares none: its GPIO4/5 are rails.

## Risks / Trade-offs

- [Stream frames compete with `fs.put` blocks on one 4608-byte link] → D3's
  alternation and byte quota; scenarios in `control-link-protocol` pin that a
  transfer in progress does not stop capture and a stream does not delay a
  `ping` beyond the exchange budget. Measured on the board in tasks 4.2.
- [A control-endpoint channel cannot be lent to a vendor tool] → stated in the
  spec and the refusal text; a later change may give one such channel a CDC slot,
  which is one table entry's endpoint and a descriptor change, with no host
  change.
- [`stream.configure` settings are not an OS port's line coding] → a
  control-endpoint channel's settings travel at `stream.open` and again whenever
  a document resolution changes them; `channel.send` never carries settings, as
  for a USB-endpoint channel.
- [A board could declare two channels on one stream] → refused as
  `channel-attribution-ambiguous` naming the stream, before any stream is opened.
- [The `uart:0` entry is removed by the next change] → its spec requirement is
  removed with it and its pins return to the pool a carrier allocates from; the
  manual never names `uart:0`, so no user-facing wording changes.

## Migration Plan

Daemon and firmware ship together under protocol `1`; there is no mixed-version
deployment. Rollback is a revert of both halves plus a regeneration of the three
stream vectors.

## Shortcuts

- [One buffer per control-endpoint table entry, at most `HAND_STREAM_MAX`] → a
  board declaring more control-endpoint channels is refused at the protocol
  layer (its stream is undeclared). Upgrade when a board needs more.
- [One bound stream in the UART receive path] → a board that wants two
  control-endpoint channels receiving at once needs a per-instance binding
  table. Upgrade when a board declares a second control-endpoint channel.
- [The stream vector checker's table is hand-copied from
  `boards/pico2/board_ctrl.c`'s control entry] → the pinned describe vector's
  table declares no control-endpoint stream. Upgrade when a pinned vector
  carries one.
