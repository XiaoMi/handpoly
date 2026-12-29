# Proposal

## Why

The board-control engine (`firmware/port/hand_ctrl.c`) is now driven by a unified per-board descriptor (`hand_board_desc_t`), but the MicroPython `hand` module (`firmware/port/modhand.c`) still exposes single-board APIs (`hand.uart_mux[1..2]` and `hand.usb_mux`) with hardcoded rail error messages, hardcoded `host`/`external` QSTRs, and temporary legacy C adapters. Upgrading `hand` to a uniform name-addressed resource interface with runtime introspection completes the board-generic firmware surface so future boards with arbitrary rail counts and mux topologies require zero changes to `modhand.c`.

## What Changes

- **BREAKING**: Replace `hand.uart_mux[n]` and `hand.usb_mux` on the MicroPython `hand` module with a single uniform `hand.mux` callable namespace:
  - `hand.mux(name)` returns a static mux handle exposing `select(state)`, `state()`, and `states()` (tuple of legal state names for that mux); unknown or non-`str` names raise `ValueError` without changing any pin.
  - `hand.mux.names()` returns a tuple of all mux names declared by the target board in descriptor order (`('uart1', 'uart2', 'usb')` on `hand_rp2354b`).
- Add `hand.board` (read-only string identifying the compiled target board, e.g. `"hand_rp2354b"`) and `hand.power.names()` (tuple of rail names declared by the target board, e.g. `('1v8', '3v3', '5v', '12v', 'dc1', 'dc2', 'dc3')` on `hand_rp2354b`).
- Make `firmware/port/modhand.c` fully board-generic: size static object pools from `HAND_BOARD_RAIL_COUNT` / `HAND_BOARD_MUX_COUNT` (safely supporting 0-rail or 0-mux boards), construct mux state strings dynamically via `mp_obj_new_str()` instead of hardcoded `MP_QSTR_host`/`MP_QSTR_external`, and build `ValueError` messages dynamically from the active board descriptor.
- **BREAKING (internal C API)**: Remove the temporary legacy compatibility wrappers from `firmware/port/hand_ctrl.h`, `firmware/port/hand_ctrl.c`, and `firmware/tests/test_board_ctrl.c` (`HAND_RAIL_COUNT`, `HAND_UART_MUX_COUNT`, `HAND_MUX_HOST`, `HAND_MUX_EXTERNAL`, `hand_mux_lookup`, `hand_uart_mux_*`, `hand_usb_mux_*`).
- Update `firmware/docs/hand-module.md` to document the generic `hand` API (`hand.board`, `hand.power`, `hand.mux`, `hand.debug`) alongside the `hand_rp2354b` board tables.
- Migrate the old-API references in `README.md` and `README.zh-CN.md` (`hand.uart_mux[n]`, `hand.usb_mux`) to the generic `hand.mux(...)` API.
- Host tooling (`host/`), control-link protocol (`control-link`), USB/DAP identity (`device-identity`), CI workflows, and adding a second target board are explicitly out of scope.

## Capabilities

### New Capabilities

<!-- None: this change evolves the existing `micropython-hand` and `micropython-machine` capabilities to a board-generic contract. -->

### Modified Capabilities

- `micropython-hand`: replace `hand.uart_mux[n]` and `hand.usb_mux` with `hand.board`, `hand.power.names()`, and `hand.mux(name)` / `hand.mux.names()` / `.states()`, generalizing rail/mux inventories and defaults to the active target board while establishing canonical mux state vocabulary rules.
- `micropython-machine`: generalize `machine.Pin`'s id whitelist requirement from hardcoded `hand_rp2354b` ranges (`12–15`, `20–47`) to all integer GPIO ids in `0..gpio_count-1` not reserved by the target board's control or debug resources (preserving `12–15` and `20–47` on `hand_rp2354b`).

## Impact

- **Firmware sources**: `firmware/port/modhand.c`, `firmware/port/hand_ctrl.h`, `firmware/port/hand_ctrl.c`.
- **Tests & docs**: `firmware/tests/test_board_ctrl.c`, `firmware/tests/test_hand_ctrl_hooks.c`, `firmware/docs/hand-module.md`, `README.md`, `README.zh-CN.md`.
- **Specifications**: `openspec/specs/micropython-hand/spec.md`, `openspec/specs/micropython-machine/spec.md`.
- **Product plugins**: scripts referencing `hand.uart_mux[1]` / `hand.uart_mux[2]` / `hand.usb_mux` migrate to `hand.mux("uart1")` / `hand.mux("uart2")` / `hand.mux("usb")`.
- **Unchanged**: `host/`, `openspec/fixtures/`, `.github/workflows/`, `firmware/boards/hand_rp2354b/` wiring and hardware behavior.
