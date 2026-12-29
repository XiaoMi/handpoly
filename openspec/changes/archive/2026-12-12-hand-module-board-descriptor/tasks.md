# Tasks

This change is an internal refactoring with zero externally observable behavior changes (`skip_specs: true`; no specification deltas). All decisions refer to `design.md` D1–D7.

## 1. Board descriptor contract and `hand_rp2354b` board tables

- [x] 1.1 Create pure-C, SDK-free `firmware/port/hand_board.h` (design D1) defining `HAND_MUX_MAX_PINS`, `hand_rail_set_fn`, `hand_mux_apply_fn`, `hand_rail_desc_t`, `hand_mux_state_t`, `hand_mux_desc_t`, `hand_board_desc_t`, and `extern const hand_board_desc_t hand_board`. Verify `cc -std=c11 -Wall -Wextra -Werror -fsyntax-only -x c firmware/port/hand_board.h` exits 0 with zero pico-sdk or MicroPython includes.
- [x] 1.2 Add `HAND_BOARD_RAIL_COUNT` (`7U`) and `HAND_BOARD_MUX_COUNT` (`3U`) to `firmware/boards/hand_rp2354b/board_config.h`, create `firmware/boards/hand_rp2354b/board_ctrl.c` defining the 7 rails (`1v8`..`dc3`), 3 unified muxes (`uart1`, `uart2`, `usb`), and 4 debug reserved pins (`HAND_BOARD_SWCLK_PIN`, `HAND_BOARD_SWDIO_PIN`, `18`, `19`) with `static_assert`s pinning array counts to `board_config.h`, and update `firmware/cmake/board.cmake` + `firmware/cmake/micropython.cmake` (design D6) to require and link `${HAND_BOARD_DIR}/board_ctrl.c`. Verify `cc -std=c11 -Wall -Wextra -Werror -Ifirmware/boards/hand_rp2354b -Ifirmware/port -fsyntax-only firmware/boards/hand_rp2354b/board_ctrl.c` exits 0, and confirm CMake configure fails cleanly when a board directory is missing `board_ctrl.c`.

## 2. Shared control engine, 64-bit group pin seam, and host contract tests

- [x] 2.1 Update `firmware/port/hand_ctrl.h` and `firmware/port/hand_gpio.c` (design D3, D5): replace `hand_pin_level_pair` / `hand_pin_drive_pair` with `hand_pin_level_group` / `hand_pin_drive_group` implemented over `gpio_put_masked64` / `gpio_set_dir_out_masked64`, declare the generic descriptor-backed API (`hand_board_id`, `hand_rail_count`, `hand_mux_*`) alongside the temporary legacy `hand_uart_mux_*` / `hand_usb_mux_*` adapters and `#ifdef HAND_CTRL_TEST_HOOKS` `hand_ctrl_reset_state()`, and refactor `firmware/port/hand_ctrl.c` (design D2, D3, D4, D5) to drive all operations and `hand_pin_id_status()` solely from `hand_board` with zero-init `touched[]` state tracking and cross-bank atomic mux refusal. Verify `git diff firmware/port/modhand.c firmware/port/machine_pin.c` is empty.
- [x] 2.2 Add pure-C host contract tests `firmware/tests/test_board_ctrl.c`, `firmware/tests/test_hand_ctrl_hooks.c`, and `firmware/tests/run_board_contract.sh` (design D7) checking static descriptor invariants (uniqueness, bounds, zero GPIO overlap, same 32-bit SIO bank, SWD/UART pin reservation), runtime invariants (D4 boot defaults, D5 level-before-drive, D6 rail off, D8 derived `Pin` whitelist including negative and `256` ids, D9 invalid-input zero writes, legacy `hand_uart_mux_*`/`hand_usb_mux_*` equivalence), and synthetic hook/edge cases (active-low rail, custom `set`/`apply` callbacks, non-zero `default_state`, cross-bank atomic refusal, 0-rail/0-mux bounds). Verify `bash firmware/tests/run_board_contract.sh` compiles with `-std=c11 -Wall -Wextra -Werror` and passes all assertions.

## 3. Clean firmware build, formatting, and on-board equivalence verification

- [x] 3.1 Verify `clang-format --dry-run -Werror` passes on all new and modified C/H files, run clean firmware builds (without reusing stale `genhdr/`) via both `cmake -S firmware -B build -DPICO_BOARD=hand_rp2354b -DPICO_NO_PICOTOOL=1 && cmake --build build -j` and `cmake -S firmware --preset hand_rp2354b && cmake --build --preset hand_rp2354b -j` with 0 warnings (confirming MicroPython QSTR preprocessing passes with `hand_board.h`), and run `openspec validate --all --strict`.
- [x] 3.2 On-hardware equivalence verification on `hand_rp2354b` (when a board is attached): flash the built UF2 and confirm REPL behavior is unchanged for `hand.power.rail(...)` / `all_off()`, `hand.uart_mux[1]` & `[2]` `.select(...)` / `.state()`, `hand.usb_mux.select(...)` / `.state()`, soft-reset state preservation, and `machine.Pin` allowed (`12`, `20`, `32`) vs refused (`0`, `7`, `8`, `16`, `18`, `19`, `48`, `-1`, `256`) ids. Record checkout, host, commands, and outcomes (or state explicitly as unverified if no board is attached).

## Workflow follow-up

- [x] Review implementation and verification outcomes, then archive the change once all review requirements are satisfied.
- [x] Run `openspec validate --all --strict` after archive.
