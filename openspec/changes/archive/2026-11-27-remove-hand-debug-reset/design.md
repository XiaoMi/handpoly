# Design

## Context

`hand.debug` currently exposes five methods. The reset trio (`reset`,
`reset_hold`, `reset_release`) is the only driver of the target reset line
(GPIO19) in the firmware: `modhand.c` methods call `hand_reset_pulse/hold/release`
in `hand_ctrl.c`, and nothing else — not the DAP worker, not the control link —
touches that line. The DAP side deliberately never drives nRESET and rejects
nRESET-low `DAP_SWJ_Pins` requests (`src/dap/probe.c`: "There is no nRESET
wire"). Host regression tests exercise the reset line through the
`fake_hand_pins` seam in `tools/test_hand.c`. See proposal.md for motivation.

## Goals / Non-Goals

**Goals:**
- Remove the reset methods from the `hand.debug` Python surface and the C layer
  behind them, so no firmware path drives GPIO19.
- Keep the host regression suite green with the narrowed surface.

**Non-Goals:**
- Any change to the DAP side: `probe.c` / `probe_hal` stay as they are; the
  "no nRESET wire" stance remains accurate.
- Wiring GPIO19 into the probe HAL (`DAP_SWJ_Pins` driving nRESET) — deferred
  to a future change; it will design against `probe_hal`, not reuse this seam.
- Restricting GPIO19 in `machine.Pin`; the `micropython-machine` capability is
  untouched.

## Decisions

- **Delete the C layer outright; no dormant seam.** `hand_reset_pulse/hold/release`,
  `HAND_PIN_RESET` and `HAND_RESET_PULSE_MS` go away with their only caller.
  Alternative considered: keep the functions uncalled for the future probe-HAL
  work — rejected: dead code, and the fake-pins seam and its test expectations
  would keep carrying reset behaviour nothing uses. The future change will want
  a different interface (worker-side, epoch-aware) anyway.
- **GPIO19 stays an open pad.** After removal nothing configures or drives it;
  its boot state is the pico-sdk pad default, as it already was before the
  first reset call today. `machine.Pin(19)` remains the script escape hatch —
  it is a capability of the machine module, not a `hand` contract.
- **Negative guarantees about the reset line stay in the spec.** The boot-default
  requirement ("the target reset line undriven") and the soft-reset preservation
  list keep their reset-line wording: after removal they are promises not to
  touch GPIO19, still true and still enforced by the regression suite. Dropping
  them would also be impossible through a delta — MODIFIED replaces a whole
  requirement block, so scenarios cannot be removed that way.
- **Exact-surface assertions are the guard.** `test_hand.c` asserts `hand.debug`
  exposes exactly `select` and `state`, with `AttributeError` checks for the
  removed names — matching the delta's "Reset names are gone" scenario.

## Risks / Trade-offs

- [An out-of-tree plugin calls `hand.debug.reset*`] → It gets `AttributeError`;
  the delta's Migration section names the replacements (debug session reset or
  `hand.power` cycling). No in-repo consumer remains after updating
  `tools/h743bench/actions.py`.
- [A DUT's reset circuit has no pull-up and needed the firmware-held high] →
  Unchanged from today's boot default (undriven until first call). A script can
  still hold the pad via `machine.Pin` where a specific DUT needs it.

## Migration Plan

Single firmware release; revert restores the API. Spec sync happens from the
delta at archive; the `micropython-hand` Purpose sentence (dropping "target
reset line") is edited in the main spec as part of this change's tasks, since
deltas do not carry Purpose for existing capabilities.

## Open Questions

None.
