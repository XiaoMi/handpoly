# Proposal

## Why

`machine.Pin`'s id guard is a blacklist (`hand_pin_id_refused`): it refuses
GPIO0–11 and GPIO16–17 and lets every other id through, and the id is then cut
to its low eight bits before use — so `Pin(256)` reaches GPIO0 and
`Pin(-240)` reaches GPIO16, a hole the spec documents as an accepted
limitation. Two more DUT debug-header nets, GPIO18 (SWO) and GPIO19
(nRESET_OUT), are currently script-drivable although no script-facing API
owns them. A blacklist only stays safe while every board net is remembered in
the refusal set; a whitelist is safe by construction: anything not explicitly
exposed is refused, on the id exactly as written.

## What Changes

- **BREAKING**: `machine.Pin` switches from refusal groups to a whitelist. The
  only constructible ids become GPIO12–15 and GPIO20–47.
- **BREAKING**: `Pin(18)` (SWO) and `Pin(19)` (nRESET_OUT) — accepted today —
  now raise `ValueError`.
- **BREAKING**: ids outside the 48-pad bank (negative or ≥ 48) are refused on
  the id as written; the low-8-bit truncation is no longer reachable through
  `Pin`, so `Pin(256)` refuses instead of aliasing `Pin(0)` and `Pin(-240)`
  refuses instead of aliasing `Pin(16)`.
- Refusals come in two classes with distinct messages: **reserved** ids
  (GPIO0–11 board control nets, GPIO16–19 DUT debug-header nets) report the
  id as reserved by the board; **non-existent** ids (negative or ≥ 48) report
  that the id names no GPIO on this board. Both name the id and both are
  checked before any register write, id check before arity check, as today.
- `hand_pin_id_refused()` in `hand_ctrl` is replaced by a whitelist test.
- Docs (`docs/hand-module.md`) and the host test suite (`tools/test_hand.c`)
  follow the new rules.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `micropython-machine`: the Pin id rules change from "two refused groups,
  everything else open (with the truncation limitation)" to a whitelist
  (12–15, 20–47) with two refusal classes — reserved vs non-existent — both
  checked on the exact id before any register write.

## Impact

- `port/hand_ctrl.c` / `port/hand_ctrl.h` — guard function inverts to a
  whitelist test; comments about the open ranges and the negative-id behavior
  are rewritten.
- `port/machine_pin.c` — call site flips to the whitelist test; refusal
  messages split into the reserved and non-existent wordings.
- `openspec/specs/micropython-machine/spec.md` — "API surface boundary" is
  modified; "Pin construction and configuration" is removed and replaced by
  the ADDED "Pin construction and id whitelist" (delta in this change).
- `docs/hand-module.md` — the pad paragraph (open ids, truncation note) is
  rewritten.
- `tools/test_hand.c` — refusal/acceptance edge cases re-pinned; the
  `Pin(19)` drive case becomes a refusal case; new cases for 18, 19, 48,
  negative and ≥ 256 ids, and both message classes.
- Scripts that drive GPIO18/19 or rely on id truncation break; whitelisted
  ids keep their exact current behavior (`Pin level read and drive`
  requirement is untouched).
