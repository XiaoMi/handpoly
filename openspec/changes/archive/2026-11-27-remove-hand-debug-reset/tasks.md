# Tasks

## 1. Remove the reset methods and their C backing

- [x] 1.1 `port/modhand.c`: delete `hand_debug_reset_fn/obj`, `hand_debug_reset_hold_fn/obj`, `hand_debug_reset_release_fn/obj` and their three `hand_debug_locals_table` entries; verify `rg "hand_debug_reset" port/modhand.c` is empty and the locals-table comment no longer counts five methods
- [x] 1.2 `port/hand_ctrl.c` / `port/hand_ctrl.h`: delete `hand_reset_pulse`, `hand_reset_hold`, `hand_reset_release`, `HAND_PIN_RESET`, `HAND_RESET_PULSE_MS` and their declarations; verify `rg "hand_reset|HAND_PIN_RESET|HAND_RESET_PULSE" port/hand_ctrl.c port/hand_ctrl.h` is empty
- [x] 1.3 Remove `hand_busy_wait_ms` from the pin seam with its only caller gone: delete the declaration and the D7 comment sentence in `port/hand_ctrl.h`, the implementation in `port/hand_gpio.c`, and `FAKE_HAND_WAIT` / `hand_busy_wait_ms` in `tools/fake_hand_pins.c/.h`; verify `rg "hand_busy_wait_ms|FAKE_HAND_WAIT" port/ tools/fake_hand_pins.*` is empty
- [x] 1.4 Firmware still builds and links: `cmake -B build && cmake --build build -j` exits clean

## 2. Host regression suite

- [x] 2.1 `tools/test_hand.c`: change the exact-surface assertion to `select` and `state` only (with `AttributeError` checks for `reset`, `reset_hold`, `reset_release`), delete the reset-behaviour tests (`test_reset_pulse` and any reset hold/release or D7-timing tests); keep the boot-state and soft-reset checks that the reset line stays undriven, per the unchanged spec requirements; verify `rg "reset" tools/test_hand.c` matches only those undriven checks and soft-reset/board-reset usages
- [x] 2.2 Full host regression passes: `tools/test_port.sh` exits 0

## 3. Documentation and in-repo consumers

- [x] 3.1 `docs/hand-module.md`: remove the reset-method paragraphs and the "reset line is undriven" sentences from the boot/soft-reset sections; keep (or add) one sentence that the module never drives nRESET_OUT and reset is the debug host's job; verify `rg "hand.debug.reset" docs/` is empty
- [x] 3.2 `tools/h743bench`: drop `hand.debug.reset_release()` from `actions.py` `power_on()` and fix its module docstring and `README.md` reset mentions; verify `rg "hand.debug.reset" tools/h743bench/` is empty and `python3 -m py_compile tools/h743bench/actions.py` succeeds

## 4. Spec sync and validation

- [x] 4.1 Edit the main spec `openspec/specs/micropython-hand/spec.md` Purpose to drop "target reset line" from the module's control list (delta specs carry no Purpose for existing capabilities); verify the Purpose names only power rails, UART mux groups and USB mux
- [x] 4.2 Change validates clean: `openspec validate remove-hand-debug-reset --strict` exits 0
