# Design

## Context

See `proposal.md` for motivation and scope. Current state after `hand-module-board-descriptor`:

- `firmware/port/hand_board.h` and `firmware/port/hand_ctrl.c` already implement the board-generic control engine (`hand_board_id()`, `hand_rail_count()`, `hand_rail_lookup()`, `hand_rail_name()`, `hand_rail_set()`, `hand_rail_state()`, `hand_rail_all_off()`, `hand_mux_count()`, `hand_mux_lookup_by_name()`, `hand_mux_name()`, `hand_mux_state_count()`, `hand_mux_state_option()`, `hand_mux_lookup_state()`, `hand_mux_select()`, `hand_mux_select_by_name()`, `hand_mux_state_index()`, `hand_mux_state_name()`, and auto-derived `hand_pin_id_status()`).
- `firmware/port/hand_ctrl.h` and `firmware/port/hand_ctrl.c` temporarily keep `HAND_RAIL_COUNT`, `HAND_UART_MUX_COUNT`, `HAND_MUX_HOST`, `HAND_MUX_EXTERNAL`, `hand_mux_lookup`, `hand_uart_mux_*`, and `hand_usb_mux_*` solely for `firmware/port/modhand.c`.
- `firmware/port/modhand.c` still hardcodes `objs[HAND_RAIL_COUNT]`, `objs[HAND_UART_MUX_COUNT]`, `MP_QSTR_host`/`MP_QSTR_external`, `"expected one of 1v8, 3v3, ..."`, and separate `hand_uart_mux_type` / `hand_uart_group_type` / `hand_usb_mux_type`.
- `firmware/port/modhand.c` is scanned by `MICROPY_SOURCE_QSTR` without pico-sdk headers, and `firmware/boards/<board>/board_config.h` is already pure C11 and on `hand-fw`'s include path.
- `firmware/lib/micropython/py/objstr.h` provides `MP_DEFINE_STR_OBJ(obj_name, str)` (used by `py/modsys.c` for `sys.platform`), and `MP_DEFINE_CONST_OBJ_TYPE` supports both `call` and `locals_dict` slots on a single static type.

## Goals / Non-Goals

**Goals:**

- Make `firmware/port/modhand.c` 100% board-agnostic: zero hardcoded rail names, mux names, mux counts, or state strings, while supporting boards with 0..N rails and 0..N muxes.
- Preserve existing `hand` module invariants: static zero-heap singleton handles (D2), soft-reset state persistence, validate-before-write exceptions (`ValueError` for invalid names/states, `TypeError` for wrong arity, `AttributeError` for absent attributes), and SDK-free QSTR preprocessing.
- Remove the temporary legacy `uart_mux` / `usb_mux` C adapters from `hand_ctrl.h`, `hand_ctrl.c`, and `test_board_ctrl.c`.
- Align `micropython-hand`, `micropython-machine`, and `firmware/docs/hand-module.md` with the generic resource surface.

**Non-Goals:**

- Maintaining backwards-compatible `hand.uart_mux` or `hand.usb_mux` aliases (explicitly dropped in favor of a single clean generic API).
- Changing `hand.debug` (`swd-uart-mode` / `dut-uart-bridge`), `machine.Pin` runtime logic, host crates, control-link protocol, or CI workflows.
- Adding a second concrete target board.

## Decisions

### D1 - `hand.board` is a ROM string constant via `MP_DEFINE_STR_OBJ`

`modhand.c` includes `"py/objstr.h"` and `"board_config.h"` (both SDK-free) and declares:

```c
static const MP_DEFINE_STR_OBJ(hand_board_str_obj, HAND_BOARD_ID);
```

Exported in `hand_module_globals_table` as `{MP_ROM_QSTR(MP_QSTR_board), MP_ROM_PTR(&hand_board_str_obj)}`, matching MicroPython's own `sys.platform` pattern in `py/modsys.c`. Zero heap allocation, zero RAM overhead, and naturally read-only on the ROM module globals table.

Alternatives rejected:
- Exposing `hand.board()` as a function: adds parentheses for a compile-time constant that never changes at runtime.

### D2 - `hand.mux` is a callable singleton namespace returning static `hand_mux_obj_t` handles

Replace `hand_uart_mux_type`, `hand_uart_group_type`, and `hand_usb_mux_type` with two small types:

1. `hand_mux_ns_type` (singleton `hand_mux_singleton`):
   - `call` slot (`hand_mux_ns_call`): calls `mp_arg_check_num(n_args, n_kw, 1, 1, false)` (wrong arity raises `TypeError`), validates `mp_obj_is_str(args[0])`, looks up via `hand_mux_lookup_by_name()`, and returns `&objs[mux]` or raises a dynamic `ValueError`.
   - `locals_dict`: exposes `names` (`hand.mux.names()`), returning a tuple of all board mux names in descriptor order.
2. `hand_mux_type` (`hand_mux_obj_t { mp_obj_base_t base; uint8_t mux; }`):
   - Static pool sized `(HAND_BOARD_MUX_COUNT > 0U ? HAND_BOARD_MUX_COUNT : 1U)` (zero heap, soft-reset safe, valid C11 even when `HAND_BOARD_MUX_COUNT == 0`).
   - `print`: `mux('<name>')`.
   - `locals_dict`: exposes `select(state)`, `state()`, and `states()`.

`hand_rail_obj()` likewise switches its static pool from `HAND_RAIL_COUNT` to `(HAND_BOARD_RAIL_COUNT > 0U ? HAND_BOARD_RAIL_COUNT : 1U)`, and `hand.power` adds `names()` alongside `rail(name)` and `all_off()`.

Alternatives rejected:
- Subscript syntax `hand.mux["usb"]`: mixes `KeyError`/`TypeError` with `hand.power.rail("3v3")`'s `ValueError` lookup contract; callable `hand.mux("usb")` keeps lookup ergonomics and exception types uniform across `hand.power.rail(...)` and `hand.mux(...)`.

### D3 - Dynamic string returns and dynamic `ValueError` formatting without per-board QSTRs

- `mux.state()` returns `mp_obj_new_str(s, strlen(s))` from `hand_mux_state_name(self->mux)` instead of hardcoding `MP_QSTR_host` / `MP_QSTR_external`.
- `hand.power.names()`, `hand.mux.names()`, and `mux.states()` share a small helper building a `tuple` of `mp_obj_new_str()` items (returning `mp_const_empty_tuple` when count is 0).
- Invalid rail name, mux name, or mux state raises `ValueError` through a bounded stack formatter (`char msg[192]`) producing `"expected one of <a, b, ...>"` (with clean truncation ellipsis if a future board has very long lists, or `"no <resource> on this board"` when count is 0), passed to `mp_raise_msg_varg(&mp_type_ValueError, MP_ERROR_TEXT("%s"), msg)`.

Alternatives rejected:
- Pre-registering every board's rail/mux/state names in per-board `qstrdefs`: complicates `micropython.cmake` qstr scanning and increases stale-`genhdr/` hazards whenever a board edits a name.

### D4 - Delete temporary legacy mux adapters from `hand_ctrl` and `test_board_ctrl`

Remove `HAND_RAIL_COUNT`, `HAND_UART_MUX_COUNT`, `HAND_MUX_HOST`, `HAND_MUX_EXTERNAL`, `hand_mux_lookup`, `hand_uart_mux_group_valid`, `hand_uart_mux_select`, `hand_uart_mux_state`, `hand_usb_mux_select`, and `hand_usb_mux_state` from `firmware/port/hand_ctrl.h` and `firmware/port/hand_ctrl.c`, and remove `hand_test_check_legacy_muxes()` from `firmware/tests/test_board_ctrl.c`. `hand_ctrl.c` retains zero board-specific string literals (`"uart1"`, `"uart2"`, `"usb"`, `"host"`, `"external"` all disappear from `hand_ctrl.c`).

### D5 - Clean `genhdr/` rebuild for removed/added QSTRs

Replacing `MP_QSTR_uart_mux` / `MP_QSTR_uart_mux_group` / `MP_QSTR_usb_mux` / `MP_QSTR_host` / `MP_QSTR_external` with `MP_QSTR_board` / `MP_QSTR_mux` / `MP_QSTR_names` / `MP_QSTR_states` changes `MICROPY_SOURCE_QSTR` output. Per `firmware/cmake/micropython.cmake`, verification builds must run from a clean build directory (or wipe `genhdr/`) so no stale qstr entries linger.

### D6 - Documentation surface follows the generic API

`firmware/docs/hand-module.md` documents `hand.board`, `hand.power` (`rail`, `names`, `all_off`), `hand.mux` (`hand.mux(name)`, `names`, `select`, `state`, `states`), and `hand.debug`, with the `hand_rp2354b` resource tables, replacing the per-mux API sections. `README.md` and `README.zh-CN.md` migrate their `hand.uart_mux[n]` / `hand.usb_mux` references to `hand.mux("uart1")` / `hand.mux("uart2")` / `hand.mux("usb")` with each language's wording otherwise unchanged.

## Risks / Trade-offs

- [Breaking API change for existing plugin scripts using `hand.uart_mux[n]` or `hand.usb_mux`] → Intentionally accepted for long-term multi-board generality; migration is mechanical (`hand.uart_mux[1]` -> `hand.mux("uart1")`, `hand.usb_mux` -> `hand.mux("usb")`) and documented in the `specs/micropython-hand/spec.md` REMOVED-requirement migration notes and this design's Migration Plan.
- [Dynamic `mp_obj_new_str` allocates a short string on the MicroPython GC heap when calling `state()`, `names()`, or `states()`] → Negligible allocation on an already GC-managed REPL; the underlying resource handles and C switched-state records remain 100% static outside the Python heap (preserving soft-reset immunity).
- [Long rail/mux/state lists could exceed a fixed stack error buffer] → Formatter bounds writes strictly (`snprintf`/remaining-length accounting) and appends `...` if truncated, so stack overflow is impossible.

## Migration Plan

Single firmware image update; flash layout, stored files, control-link protocol, and hardware defaults are unchanged. Any product plugin scripts calling `hand.uart_mux[1]`, `hand.uart_mux[2]`, or `hand.usb_mux` update to `hand.mux("uart1")`, `hand.mux("uart2")`, and `hand.mux("usb")`.
