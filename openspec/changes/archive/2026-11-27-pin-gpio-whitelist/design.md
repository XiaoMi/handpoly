# Design

## Context

The guard today is `hand_pin_id_refused()` in `port/hand_ctrl.c:154`: a
boolean blacklist over two id ranges (0–11 board control, 16–17 debug lines),
with negative ids explicitly waved through ("count as free") and the id cut
to its low eight bits in `machine_pin_make_new` (`port/machine_pin.c`) after
the check — the documented truncation hole. The refusal message is a single
wording ("is reserved by the board; use the hand module") for every refused
id, including ids that name no pad at all. `tools/test_hand.c` pins refusal
cases (0, 1, …) and acceptance cases (12, 18, 32, 47) behind
`tools/fake_machine_gpio`. See proposal.md — Why for the motivation.

## Goals / Non-Goals

- Goals: whitelist semantics on the exact id as written; two observable
  refusal classes (reserved vs non-existent); one source of truth for which
  pads the board exposes to scripts; spec, docs, and host tests updated
  together.
- Non-Goals: no claim/conflict tracking between scripts and board code (the
  whitelist is the only Pin-side check, per spec); no change to `hand`-module
  pin handling, mux/rail code, or the DAP's own use of GPIO16–19; no
  runtime-configurable pin list.

## Decisions

- **D1 — Guard stays in `hand_ctrl`, as a status, not a boolean.**
  Replace `bool hand_pin_id_refused(long)` with
  `hand_pin_id_status(long) -> enum { HAND_PIN_ID_ALLOWED, HAND_PIN_ID_RESERVED,
  HAND_PIN_ID_NONEXISTENT }` in `port/hand_ctrl.{c,h}`. `hand_ctrl` is where
  the board's net allocation is already documented (rail enables, mux
  selects, debug header); keeping the classification there keeps one source
  of truth, and the three-way status carries the message-class decision
  without a second board-knowledge site in `machine_pin.c`. Alternative
  considered: keep a boolean allowed/refused and derive the class at the call
  site — rejected because the class boundary (0–47 vs outside) is board
  knowledge, not presentation.

- **D2 — Whitelist encoded as explicit ranges, not a bitmap table.**
  `id >= 12 && id <= 15 || id >= 20 && id <= 47`, next to a comment naming
  each group's nets (12–15 open, 16–19 SWCLK/SWDIO/SWO/nRESET_OUT, 0–11
  power/mux control). Mirrors how the spec states the rule; a 48-entry bitmap
  adds a table to maintain for no gain at 48 pads.

- **D3 — Refusal wording per class, both naming the id.**
  RESERVED → `"Pin(%d) is reserved by the board"`; NONEXISTENT →
  `"Pin(%d) is not a GPIO on this board"`. The old "; use the hand module"
  hint is dropped: it is true for 0–11 and 16–17 but not for SWO (no script
  API at all) and nRESET_OUT (the debug host's line).

- **D4 — Check order and truncation site unchanged.**
  `machine_pin_make_new` still checks the id before `mp_arg_check_num` (so
  `Pin(48)` with no mode names the id, as `Pin(16)` does today), and the
  `(uint8_t)id` cut stays where it is — it is simply unreachable for refused
  ids, and every allowed id fits a byte. The reachable-behavior change is
  exactly the spec's: out-of-whitelist ids refuse instead of aliasing.

- **D5 — Tests and docs move in the same change.**
  `tools/test_hand.c`: the `Pin(19)`-drives-GPIO19-high case flips to a
  refusal; refusal cases gain 11, 16, 17, 18, 19 (reserved) and 48, −1, 256,
  −240 (non-existent), asserting the message class; acceptance cases gain 15,
  20, 47 alongside 12 and 32. `docs/hand-module.md`'s pad paragraph states
  the whitelist and replaces the truncation sentences with the non-existent
  refusal. `tools/fake_machine_gpio.h`'s "the reset line is GPIO19" comment
  stays as a wiring fact.

## Risks / Trade-offs

- [Existing scripts driving GPIO18/19 or relying on truncation break]
  → These nets were never script property (SWO has no API; nRESET_OUT is the
  debug host's), and the shipped plugin hooks use `hand.power`, not
  `machine.Pin`. The breakage is the intended boundary, announced by the
  BREAKING marks in the proposal.
- [Docs/spec/tests drift from the range constants]
  → D2's comment and the spec quote the same ranges; the host tests re-pin
  every boundary id in the spec scenarios (12, 15, 20, 32, 47 allowed; 11,
  16, 17, 18, 19, 48 refused; alias ids 256, −240).
- [A future board revision reallocates pads]
  → The whitelist makes the failure mode refusal (safe) instead of silent
  access; only `hand_ctrl`'s ranges and comment need updating.

## Migration Plan

Single firmware image; no data migration. Roll out by flashing; scripts that
hit the new refusals see `ValueError` at construction, before any register
write. Rollback is reverting the commit — the guard shape is self-contained.

## Open Questions

None — the whitelist content (12–15, 20–47), the 18/19 nets (SWO,
nRESET_OUT), and the two refusal classes were settled during exploration.
