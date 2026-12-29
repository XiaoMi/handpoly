# Proposal

## Why

Target reset control lives on `hand.debug` as a script-driven parallel path, while
the firmware's debug architecture already assigns reset to the SWD protocol: the
CMSIS-DAP side deliberately never drives the nRESET line ("There is no nRESET
wire" — `DAP_SWJ_Pins` rejects nRESET-low requests), and a host resets the DUT
through protocol mechanisms that need no wire (SYSRESETREQ, SWD line reset). A
named GPIO driver on the REPL invites accidental DUT resets from product plugins
and duplicates a responsibility the debug protocol already owns.

## What Changes

- **BREAKING**: `hand.debug` loses `reset`, `reset_hold` and `reset_release`. It
  exposes exactly `select` and `state`.
- The firmware stops driving the target reset line (GPIO19) from every layer: the
  three `hand.debug.reset*` methods and the `hand_reset_*` C functions behind them
  are deleted, not parked.
- Nothing else changes for the DUT debug header: `machine.Pin(19)` stays open to
  scripts as it is today (the `micropython-machine` capability is untouched), the
  DAP side keeps reporting nRESET high and un-driven, and `hand.debug.select` /
  `state` keep the `swd-uart-mode` semantics.
- Out of scope, deferred: wiring GPIO19 into the probe HAL so `DAP_SWJ_Pins` can
  actually drive nRESET. That reverses a recorded DAP design decision and is a
  separate future change.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `micropython-hand`: Remove the requirements "Target reset line control" and
  "Target reset is independent of the line function". Reword "Debug line function
  select" so it defines the whole `hand.debug` surface (exactly `select` and
  `state`) instead of an "also" bolted onto the reset requirement. Drop "target
  reset line" from the module purpose. The boot-default and soft-reset
  requirements keep their reset-line wording: those are negative guarantees (the
  firmware leaves the line undriven), which stay true — and stay enforced by the
  regression suite — once the controls are gone.

## Impact

- `port/modhand.c`: remove the three method objects and their `hand_debug_locals`
  table entries.
- `port/hand_ctrl.c` / `port/hand_ctrl.h`: remove `hand_reset_pulse`,
  `hand_reset_hold`, `hand_reset_release`, `HAND_PIN_RESET` and
  `HAND_RESET_PULSE_MS`, plus reset references in comments.
- `openspec/specs/micropython-hand/spec.md`: synced from the delta; its Purpose
  line is edited directly (deltas carry no Purpose for existing capabilities).
- `docs/hand-module.md`: drop the reset-method documentation and reset mentions in
  the boot/soft-reset sections.
- `tools/test_hand.c`: rewrite the exact-surface assertion for `hand.debug`
  (two methods), delete the reset-behaviour tests, adjust the soft-reset
  preservation test.
- `tools/h743bench/actions.py`: drop its `hand.debug.reset_release()` call.
- No spec change to `swd-uart-mode` or `micropython-machine`; no USB, DAP or
  control-link behavior changes.
