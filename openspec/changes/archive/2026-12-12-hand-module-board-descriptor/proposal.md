# Proposal

## Why

After parameterizing the build target and low-level hardware HALs behind `firmware/boards/<board>/`, the board-control layer (`firmware/port/hand_ctrl.c`) still hardcodes `hand_rp2354b`'s exact power rails (GPIO0–6), USB mux (GPIO7), complementary UART mux pairs (GPIO8–11), and `machine.Pin` reservation ranges (`0–11`, `16–19`). Separating per-board control topology and optional custom switching semantics from the shared control engine — while keeping the MicroPython `hand` and `machine` APIs unchanged — lets future boards vary rail counts, pin polarities, and mux implementations without duplicating core safety invariants or drifting the `machine.Pin` whitelist.

## What Changes

- Define a pure-C, SDK-free board-control descriptor contract in `firmware/port/hand_board.h` (`hand_rail_desc_t`, `hand_mux_desc_t`, `hand_board_desc_t`):
  - Power rails declare name, optional direct GPIO pin, active polarity (`active_high`), and an optional custom `set` callback for non-GPIO backends.
  - All board muxes share one unified descriptor table (`muxes[]`) declaring name, owned GPIO pins (`0..HAND_MUX_MAX_PINS`), legal state table (`states[]`), boot hardware-strap default (`default_state`), and an optional custom `apply` callback (for sequenced transitions such as break-before-make or external expanders; `NULL` uses the shared atomic multi-pin GPIO engine).
  - Non-rail/non-mux reserved pads (debug lines, buses, etc.) are listed in `reserved_pins[]`.
- Add `firmware/boards/hand_rp2354b/board_ctrl.c` describing `hand_rp2354b`'s 7 rails (`1v8`..`dc3`), 3 muxes (`uart1`, `uart2`, `usb`), and 4 debug reserved pins (GPIO16–19), add `HAND_BOARD_RAIL_COUNT` / `HAND_BOARD_MUX_COUNT` to `firmware/boards/hand_rp2354b/board_config.h`, and update `firmware/cmake/board.cmake` + `firmware/cmake/micropython.cmake` to require and link each target's `board_ctrl.c`.
- Generalize the narrow GPIO seam (`firmware/port/hand_ctrl.h`, `firmware/port/hand_gpio.c`) from two-pin pair helpers (`hand_pin_level_pair` / `hand_pin_drive_pair`) to 64-bit multi-pin group helpers (`hand_pin_level_group` / `hand_pin_drive_group`).
- Refactor `firmware/port/hand_ctrl.c` into the shared pure-C board-control engine backed by `hand_board`:
  - Expose generic descriptor-driven rail and mux operations while retaining thin legacy `hand_uart_mux_*` / `hand_usb_mux_*` wrappers in `hand_ctrl.c` so `firmware/port/modhand.c` requires zero MicroPython API changes in this step.
  - Derive `hand_pin_id_status()` automatically from `hand_board.gpio_count`, rail pins, mux pins, and `reserved_pins[]` instead of hardcoded pin-number ranges.
  - Preserve boot-default state reporting for arbitrary `default_state` indices with zero boot-time GPIO writes and zero Python-heap allocations.
- Add a pure-C host contract test suite (`firmware/tests/test_board_ctrl.c` + `firmware/tests/run_board_contract.sh`) against a recording fake pin seam, verifying descriptor invariants (uniqueness, pin bounds, zero GPIO overlap, same 32-bit SIO bank for atomic multi-pin muxes, debug/UART pin reservation) and runtime invariants (D4 boot defaults, D5 level-before-drive, D6 rail off drive, D8 derived `Pin` whitelist, D9 invalid-input zero-write refusal) across every repository board plus a synthetic custom-hook board.
- Externally observable MicroPython APIs (`hand.power`, `hand.uart_mux[n]`, `hand.usb_mux`, `hand.debug`, `machine.Pin`), USB/DAP identity, control-link protocol, and CI workflows are unchanged. Upgrading `hand` to the generic MicroPython resource API (`hand.board` / `hand.mux(name)`), adding a second real board, and wiring CI matrices are explicitly deferred to subsequent changes.

## Capabilities

### New Capabilities

None. This change is a pure internal refactoring of the firmware's board-control layer with zero changes to externally observable behavior.

### Modified Capabilities

None. No specification requirements change; every existing requirement and scenario in `micropython-hand` and `micropython-machine` continues to hold identically on `hand_rp2354b`. `.openspec.yaml` sets `skip_specs: true` accordingly.

## Impact

- **Build system**: `firmware/cmake/board.cmake`, `firmware/cmake/micropython.cmake`, `firmware/boards/hand_rp2354b/board_config.h`, `firmware/boards/hand_rp2354b/board_ctrl.c` (new).
- **Firmware sources**: `firmware/port/hand_board.h` (new), `firmware/port/hand_ctrl.h`, `firmware/port/hand_ctrl.c`, `firmware/port/hand_gpio.c`.
- **Host-runnable firmware tests**: `firmware/tests/test_board_ctrl.c` (new), `firmware/tests/test_hand_ctrl_hooks.c` (new), `firmware/tests/run_board_contract.sh` (new).
- **Unchanged**: `firmware/port/modhand.c`, `firmware/port/machine_pin.c`, `host/`, `openspec/specs/`, `openspec/fixtures/`, `.github/workflows/`.
