# Design

## Context

See `proposal.md` — Why. Current shape, all in `hand_core1_diag_tick()`
(`port/core1.c`), once a second: three `snprintf` calls into stack buffers, each
followed by `hand_ctl_emit()`, which queues into the control link's 4096-byte
output arena; `hand_ctl_poll()` flushes that arena to CDC 1. The 12 DAP counters are already permanent,
never-reset objects in `src/dap/dap_stats.h` with a single writer (the DAP
worker); the tick only read them for the third line.

## Goals / Non-Goals

- Goal: nothing reaches the control link from firmware code, and the numbers a
  future framed `diag` needs survive in the image.
- Non-goal: framing, CBOR, `ping`, or any producer for the serializer.

## Decisions

**D1 — The record holds only what is not already retained.** A 7-field struct
(`hb`, `rx`, `rxdrop`, `drop`, `c0v`, `stk`, `wstk`), replaced whole each tick.
The 12 DAP counters are not copied into it: `hand_dap_stats` is already a
permanent single-writer object, and a second copy could only go stale or
disagree with it.

**D2 — Sampling stays at one second, in the tick.** The cadence is the sample
interval, and the tick also calls the two stack-watermark helpers. Sampling
lazily inside a getter would be cheaper but would splice numbers taken at
different moments: `hb` is written on core 1, `rx`/`rxdrop`/`drop` move on core
0's own writes, so only a single-instant copy is coherent.

**D3 — The record is reachable through a getter, not a write-only static.**
A static object that is only written and whose address never escapes is subject
to dead-store elimination, so at `-O3` the "record" could vanish from the image
while the source still looks like it records. Returning `const struct
hand_diag *` from `hand_core1_diag()` makes the address escape. Rejected: `volatile`
on every field (works, but says "hardware may change it", which is false and
would invite the wrong conclusions from readers).

**D4 — Texts are deleted, not gated.** No build option re-enables the dump: a
second code path would need the parser, the flag and a test that no host can run
in CI, and the decision here is that the capability goes away until framing
carries it. The `[core1]` example line survives in hand's `control-link` spec (`Diag
event data`: one line, no trailing newline), which is where that line's text will
be regenerated from; the `[dap]` formats survive only in the deleted code.

**D5 — The board tools lose their dependent assertions, and keep the rest.**
`diagnostic()`/`_diagnostic()`, the control-port fd, `--control`, the
`drop`-delta/`c0v`/`stk` assertions and the delivered-bytes arithmetic all
existed only to read the lines, so they go. The flood's VM-time budget and the
parallel tool's CPU-loop control and pyOCD stress never read the lines and stay:
they are the regression guards for a latched REPL write and for DAP/REPL
contention.

**D6 — Comments that served the removed consumers go with them.** The tick's
comments explained the line format and named the parsing tools; both facts are
gone. What replaces them states only why the sample is single-instant and why
the record is exposed through a getter.

## Risks / Trade-offs

- No board-side proof remains that a REPL flood stalls the stdio bridge. →
  Accepted in `proposal.md` (Impact); the VM-time budget still fails on a
  latched write, and the proof returns with the framed `diag` event.
- Dead-store elimination silently removing the record. → D3, plus a task that
  checks the symbol and the stores in the built image rather than trusting the
  source.
- `hand_ctl_emit()` loses its only producer and drops out of the image via
  `--gc-sections`; the arena and the flush path stay, because `hand_ctl_poll()`
  still calls `hand_ctl_link_tx_peek()`/`hand_ctl_link_tx_consume()`. A later
  reader can read that as a half-removed feature. → The serializer's requirement
  and its 73 host checks are unchanged; the framing change is the one that
  reconnects a producer.

## Open Questions

None.
