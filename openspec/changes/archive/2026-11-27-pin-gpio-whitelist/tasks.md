# Tasks

## 1. Firmware guard: whitelist status in hand_ctrl, call site in Pin

- [x] 1.1 In `port/hand_ctrl.h`, replace `bool hand_pin_id_refused(long id);`
      with an enum `hand_pin_id_status_t` of `HAND_PIN_ID_ALLOWED`,
      `HAND_PIN_ID_RESERVED`, `HAND_PIN_ID_NONEXISTENT` and the prototype
      `hand_pin_id_status_t hand_pin_id_status(long id);`, with a comment
      naming each class's nets: 0–11 power and mux control, 12–15 open,
      16–19 SWCLK/SWDIO/SWO/nRESET_OUT, anything else no pad on this board.
      Verify: `grep -n "hand_pin_id" port/hand_ctrl.h` shows only the new
      enum and prototype.
- [x] 1.2 In `port/hand_ctrl.c`, implement `hand_pin_id_status()`: RESERVED
      for 0–11 and 16–19, ALLOWED for 12–15 and 20–47, NONEXISTENT otherwise
      (negative or ≥ 48), encoded as explicit ranges per design D2; rewrite
      the block comment — the "Ids below 0 are not refused" and
      "12-15 and 18 and up are open" sentences are gone. Verify:
      `grep -n "refused" port/hand_ctrl.c port/hand_ctrl.h` finds nothing.
- [x] 1.3 In `port/machine_pin.c` `machine_pin_make_new`, switch the guard to
      `hand_pin_id_status(id)`, keeping the id check before
      `mp_arg_check_num`, and split the message per class (design D3):
      RESERVED → `"Pin(%d) is reserved by the board"`, NONEXISTENT →
      `"Pin(%d) is not a GPIO on this board"`; ALLOWED falls through to the
      existing construction path unchanged. Verify: the firmware still
      builds — `cmake --build build -j` (or a fresh `cmake -B build &&
      cmake --build build -j`) completes without error.

## 2. Host regression suite re-pinned

- [x] 2.1 In `tools/test_hand.c`, flip the `Pin(19, OUT, value=1)` drive case
      to a refusal case, and extend the refusal set with the reserved ids 11,
      16, 17, 18, 19 and the non-existent ids 48, −1, 256, −240, asserting
      the message class (reserved vs not-a-GPIO wording) and that no GPIO
      call happens before the refusal, per design D5. Verify:
      `bash tools/test_port.sh` passes with the new cases counted; paste the
      `test_hand` PASS line and the new case names.
- [x] 2.2 In `tools/test_hand.c`, extend the acceptance set with 15, 20, and
      47 alongside the existing 12 and 32 cases, keeping the assertions that
      inputs stay inputs and OUT/value writes reach the recording fake.
      Verify: `bash tools/test_port.sh` passes; paste the PASS line.
- [x] 2.3 In `tools/fake_machine_gpio.h`, keep the "the reset line is
      GPIO19" wiring note but reword if it implies Pin(19) is drivable.
      Verify: `grep -n "GPIO19" tools/fake_machine_gpio.h` shows the wiring
      fact, not a Pin-behavior claim.

## 3. Docs follow the whitelist

- [x] 3.1 In `docs/hand-module.md`, rewrite the `machine.Pin` pad paragraph:
      the whitelist is 12–15 and 20–47; GPIO18 (SWO) and GPIO19 (nRESET_OUT)
      join the refused debug-header nets 16–17; the truncation sentences
      ("the refusal looks at the id exactly as written... `Pin(256)` is
      `Pin(0)`... accepted limitation") are replaced by the two refusal
      classes with their messages. Verify: `grep -n "18–47\|Pin(256)" docs/hand-module.md`
      finds neither; `grep -n "20–47\|SWO\|not a GPIO" docs/hand-module.md`
      finds the new wording.
- [x] 3.2 Sweep the repo for other stale claims about Pin's open ranges:
      `grep -rn "12–15\|18–47\|12-15\|18-47" docs/ openspec/specs/ tools/*.md`
      and update any sentence that still describes the old open set (the
      archived change directories are history — leave them). Verify: the
      sweep lists no live doc or spec claiming 18–47 is open.

## 4. On-hardware bring-up (board attached)

- [x] 4.1 Build and flash: `cmake -B build && cmake --build build -j &&
      tools/flash.sh`, then open the REPL (`tools/board_repl.py`). Verify:
      banner readable; paste it.
- [x] 4.2 REPL scenarios for the whitelist: `machine.Pin(12, machine.Pin.IN)`
      and `machine.Pin(32, machine.Pin.IN)` construct; `machine.Pin(20,
      machine.Pin.OUT)` drives and reads back; `machine.Pin(18)`,
      `machine.Pin(19, machine.Pin.OUT, value=1)`, `machine.Pin(48)`, and
      `machine.Pin(256, machine.Pin.OUT, value=1)` each raise `ValueError`
      with the expected class wording. Paste the transcript.
- [x] 4.3 Guard-before-write spot check with a scope/logic analyzer if at
      hand: attempt `machine.Pin(19, machine.Pin.OUT, value=1)` and confirm
      the reset line stays quiet. Verify: observed level unchanged, or note
      the instrument was unavailable.
