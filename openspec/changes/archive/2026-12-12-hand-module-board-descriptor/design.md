# Design

## Context

See `proposal.md` for motivation and scope. Current state after commit `937f096` (`parameterize-firmware-board-target`):

- `firmware/cmake/board.cmake` validates `firmware/boards/${PICO_BOARD}/${PICO_BOARD}.h` and `board_config.h` before `pico_sdk_init()`, sets `HAND_BOARD_DIR`, and adds it to `hand-fw` and `hand-dap` include paths.
- `firmware/boards/hand_rp2354b/board_config.h` is pure C11 (zero pico-sdk/MicroPython headers) and owns chip/wiring constants (`HAND_BOARD_ID`, `HAND_BOARD_GPIO_COUNT`, `HAND_BOARD_FLASH_SIZE_BYTES`, `HAND_BOARD_SWCLK_PIN`, `HAND_BOARD_SWDIO_PIN`, `HAND_BOARD_DUT_UART_*`).
- `firmware/port/hand_ctrl.h` and `firmware/port/hand_ctrl.c` are pure C11 with no SDK or MicroPython headers, holding `hand_rp2354b`'s hardcoded 7 rails (GPIO0–6), USB mux (GPIO7), 2 complementary UART mux pairs (GPIO8–11), static state arrays, and hardcoded `hand_pin_id_status()` ranges (`12–15`, `20–47` allowed; `0–11`, `16–19` reserved).
- `firmware/port/hand_gpio.c` is the only device-side implementation of the narrow pin seam (`hand_pin_level`, `hand_pin_drive`, `hand_pin_level_pair`, `hand_pin_drive_pair`), already using 64-bit `gpio_put_masked64` / `gpio_set_dir_out_masked64` and `static_assert(NUM_BANK0_GPIOS == HAND_BOARD_GPIO_COUNT)`.
- `firmware/port/modhand.c` and `firmware/port/machine_pin.c` include `hand_ctrl.h` and are preprocessed by `MICROPY_SOURCE_QSTR` (`firmware/cmake/micropython.cmake`) **without** pico-sdk include paths.
- `firmware/` currently has no host test harness in-tree (`AGENTS.md` notes firmware has no host suite yet).

## Goals / Non-Goals

**Goals:**

- Separate per-board control definitions (`firmware/boards/<board>/board_ctrl.c`) from the shared pure-C control engine (`firmware/port/hand_ctrl.c`) via a clean, SDK-free descriptor contract (`firmware/port/hand_board.h`).
- Support arbitrary rail counts, rail polarities, mux counts, mux state sets, and custom per-rail/per-mux hardware callbacks without changing shared engine logic.
- Enforce hardware safety invariants centrally (D4 boot defaults with zero boot writes, D5 level-before-drive atomic group writes, D6 rail off drive, D8 auto-derived `machine.Pin` whitelist, D9 validate-before-write) and verify them via host-runnable pure-C contract tests.
- Keep `firmware/port/modhand.c`, `firmware/port/machine_pin.c`, and all externally visible behavior on `hand_rp2354b` unchanged (`skip_specs: true`).

**Non-Goals:**

- Changing the MicroPython `hand` or `machine` API surfaces (deferred to the next change, which will also remove the temporary legacy mux wrappers in `hand_ctrl.c` and update `micropython-hand` / `micropython-machine` specs).
- Adding a second concrete target board or updating `.github/workflows/firmware.yml`.
- Adding I2C/SPI bus seams now (the descriptor's `has_pin = false` / `pin_count = 0` + `set`/`apply` hooks leave room for them without introducing unused bus code).

## Decisions

### D1 - Pure-C hybrid board descriptor (`firmware/port/hand_board.h`): declarative tables + optional callbacks

`firmware/port/hand_board.h` (pure C11, `<stdbool.h>` and `<stdint.h>` only, zero SDK/MicroPython headers) defines:

- `hand_rail_desc_t`: `{ const char *name; uint8_t pin; bool has_pin; bool active_high; hand_rail_set_fn set; const void *priv; }`.
- `hand_mux_state_t`: `{ const char *name; uint8_t levels; }` where bit `i` of `levels` is the logic level for `pins[i]`.
- `hand_mux_desc_t`: `{ const char *name; uint8_t pin_count; uint8_t pins[HAND_MUX_MAX_PINS]; uint8_t state_count; uint8_t default_state; const hand_mux_state_t *states; hand_mux_apply_fn apply; const void *priv; }` (`HAND_MUX_MAX_PINS = 4U`).
- `hand_board_desc_t`: `{ const char *board_id; uint8_t gpio_count; const hand_rail_desc_t *rails; uint8_t rail_count; const hand_mux_desc_t *muxes; uint8_t mux_count; const uint8_t *reserved_pins; uint8_t reserved_pin_count; }`, exported as `extern const hand_board_desc_t hand_board;`.

All board muxes live in a single unified `muxes[]` array rather than split `uart_muxes[]` and `usb_mux` fields, so adding new mux kinds or varying counts never changes `hand_board_desc_t`. When `set == NULL` / `apply == NULL`, the shared engine drives direct GPIOs through the narrow pin seam; when non-NULL, the board callback executes arbitrary switching semantics (e.g., break-before-make sequencing or external expanders) while the shared engine still enforces name validation (D9), state tracking (D4), and pin reservation (D8).

Alternatives rejected:
- Pure declarative truth tables with no callbacks: cannot represent sequenced transitions (e.g., disable OE -> change SEL -> enable OE) or non-GPIO expanders without encoding a mini bytecode interpreter.
- Giving each board its own imperative `hand_ctrl.c`: duplicates name lookup, D4/D5/D9 validation rules, and `hand_pin_id_status()`, inviting cross-board drift and missed reserved pins.

### D2 - Zero-boot-init static state tracking for arbitrary `default_state`

`firmware/boards/hand_rp2354b/board_config.h` adds compile-time counts `HAND_BOARD_RAIL_COUNT` (`7U`) and `HAND_BOARD_MUX_COUNT` (`3U`), checked against `ARRAY_SIZE(...)` via `static_assert` in `board_ctrl.c`. `hand_ctrl.c` sizes its static state storage using `(N > 0U ? N : 1U)` (avoiding invalid C11 zero-length arrays on future 0-rail/0-mux boards):

- `static bool hand_rail_on[HAND_CTRL_RAIL_SLOTS];` (zero-initialized = all off).
- `static uint8_t hand_mux_pos[HAND_CTRL_MUX_SLOTS];` + `static bool hand_mux_touched[HAND_CTRL_MUX_SLOTS];` (both zero-initialized in `.bss`). When `!hand_mux_touched[m]`, `hand_mux_state_index(m)` returns `hand_board.muxes[m].default_state`.

This preserves zero boot-time initialization and MicroPython soft-reset persistence even when a future board has `default_state != 0`. Under `#ifdef HAND_CTRL_TEST_HOOKS`, `hand_ctrl_reset_state()` clears the three arrays for host tests without compiling into firmware images.

Alternatives rejected:
- Requiring a `hand_ctrl_init()` call in `main.c`: breaks the existing invariant that nothing in `hand_ctrl.c` needs boot-time setup and risks ordering bugs before core 1 starts.

### D3 - Generalize the narrow pin seam to 64-bit multi-pin groups

Replace `hand_pin_level_pair` / `hand_pin_drive_pair` in `hand_ctrl.h` and `hand_gpio.c` with:

- `void hand_pin_level_group(const uint8_t *pins, uint8_t count, uint8_t levels_mask);`
- `void hand_pin_drive_group(const uint8_t *pins, uint8_t count);`

Single-pin `hand_pin_level` / `hand_pin_drive` stay for rails and custom hooks. `hand_gpio.c` computes 64-bit masks (`1ULL << pins[i]`), writes `gpio_put_masked64(mask, values)` in `hand_pin_level_group`, and sets `GPIO_FUNC_SIO` + `gpio_set_dir_out_masked64(mask)` in `hand_pin_drive_group` (no-op when `count == 0`).

Keeping level and drive as two distinct seam calls preserves direct host-test verification of D5 (output latches written before output enables). Because RP2350B splits GPIO 0–31 (`gpio_out`) and 32–47 (`gpio_hi_out`) into two SIO registers, a default truth-table multi-pin mux (`apply == NULL && pin_count >= 2`) must keep all its pins inside the same 32-bit half (`(pins[i] / 32U) == (pins[0] / 32U)`) to switch in a single register write. `hand_ctrl.c` guards this invariant before writing any pin (returning `false` with zero writes if violated), and the host contract test fails any board descriptor that violates it.

Alternatives rejected:
- Collapsing level and drive into a single `hand_pin_write_group()` function: hides the level-before-drive ordering behind the device-only `hand_gpio.c`, reducing what host unit tests can assert.

### D4 - Automatic `machine.Pin` whitelist derivation in `hand_ctrl.c`

`hand_pin_id_status(long id)` checks `id < 0 || id >= (long)hand_board.gpio_count` first (preserving exact refusal of negative ids, `>= gpio_count`, and low-byte aliases such as `256` before any truncation), then searches `rails[]` (where `has_pin == true`), `muxes[].pins[0..pin_count)`, and `reserved_pins[0..reserved_pin_count)` to classify `HAND_PIN_ID_RESERVED`, and otherwise returns `HAND_PIN_ID_ALLOWED`.

For `hand_rp2354b` (`gpio_count = 48`, rails `0–6`, muxes `7` + `8–9` + `10–11`, `reserved_pins = {HAND_BOARD_SWCLK_PIN, HAND_BOARD_SWDIO_PIN, 18, 19}`), the derived sets are identically `0–11, 16–19` reserved and `12–15, 20–47` allowed.

Alternatives rejected:
- Keeping a separate manual pin-range table per board: duplicates pin facts and risks exposing a rail or mux pin to `machine.Pin`.

### D5 - Generic engine API + temporary legacy adapters for untouched `modhand.c`

`hand_ctrl.h` adds the generic descriptor-backed API (`hand_board_id`, `hand_rail_count`, `hand_mux_count`, `hand_mux_lookup_by_name`, `hand_mux_name`, `hand_mux_state_count`, `hand_mux_state_option`, `hand_mux_lookup_state`, `hand_mux_select`, `hand_mux_select_by_name`, `hand_mux_state_index`, `hand_mux_state_name`) while keeping the existing `hand_uart_mux_*`, `hand_usb_mux_*`, `HAND_RAIL_COUNT`, and `HAND_UART_MUX_COUNT` declarations intact.

In `hand_ctrl.c`, the legacy `hand_uart_mux_*` and `hand_usb_mux_*` helpers resolve `"uart1"`, `"uart2"`, and `"usb"` in `hand_board.muxes[]` and delegate to `hand_mux_select_by_name` / `hand_mux_state_name`. This keeps `modhand.c` untouched and strictly separates internal refactoring (this change, `skip_specs: true`) from the upcoming MicroPython API redesign (the next change, which deletes these legacy wrappers).

### D6 - Require and link `board_ctrl.c` through `firmware/cmake/board.cmake`

`firmware/cmake/board.cmake` extends its per-board completeness check to require `${HAND_BOARD_DIR}/board_ctrl.c` alongside `${PICO_BOARD}.h` and `board_config.h`, and exports `HAND_BOARD_CTRL_SRC`. `firmware/cmake/micropython.cmake` appends `${HAND_BOARD_CTRL_SRC}` to `MICROPY_SOURCE_PORT` (and NOT `MICROPY_SOURCE_QSTR`, because `board_ctrl.c` defines no MicroPython qstrs or modules).

### D7 - Pure-C host contract test suite (`firmware/tests/`)

Add two pure-C11 host test drivers and a runner script under `firmware/tests/` (zero pico-sdk, zero MicroPython, compiled with host `cc -std=c11 -Wall -Wextra -Werror -DHAND_CTRL_TEST_HOOKS`):

1. `firmware/tests/test_board_ctrl.c`: board-agnostic contract test linked against any `firmware/boards/<board>/board_ctrl.c` + `firmware/port/hand_ctrl.c` + a recording fake pin seam. Verifies:
   - Descriptor invariants: non-empty `board_id`, count alignment with `board_config.h`, non-empty unique rail/mux/state names, valid pin bounds (`< gpio_count`), non-pin rails/muxes provide callbacks, zero GPIO overlap across rails/muxes/reserved pins, same 32-bit SIO bank for atomic multi-pin muxes, and `HAND_BOARD_SWCLK_PIN`/`SWDIO_PIN`/`DUT_UART_TX_PIN`/`DUT_UART_RX_PIN` all classified `HAND_PIN_ID_RESERVED`.
   - Runtime invariants: boot touches zero pins and reports rail `false` / mux `default_state` (D4); rail on/off respects `active_high` and calls `level` before `drive` (D5/D6); `hand_rail_all_off()` drives every rail off; every mux state calls `level_group` before `drive_group` with exact pins and bitmask and updates `state` (D5); invalid names/indices/NULL emit zero pin writes (D9); `hand_pin_id_status()` matches the exact reserved/allowed/nonexistent partition including negative and `256` inputs (D8); legacy `hand_uart_mux_*` / `hand_usb_mux_*` equivalence on `hand_rp2354b`.
2. `firmware/tests/test_hand_ctrl_hooks.c`: links `firmware/port/hand_ctrl.c` against a synthetic descriptor exercising extension paths not used by `hand_rp2354b` — active-low rail, non-GPIO rail with custom `set` hook, mux with `default_state != 0`, mux with custom `apply` hook (e.g., break-before-make sequence), cross-bank atomic mux refusal (zero writes), and bounds safety when counts are 0.
3. `firmware/tests/run_board_contract.sh`: iterates every complete board directory under `firmware/boards/*`, compiles and runs `test_board_ctrl.c` for each, and compiles and runs `test_hand_ctrl_hooks.c`.

## Risks / Trade-offs

- [Temporary legacy wrappers in `hand_ctrl.c` assume `"uart1"`, `"uart2"`, `"usb"` exist on `hand_rp2354b`] → Explicitly scoped to this intermediate refactor while `hand_rp2354b` is the sole target; removed in the next change when `modhand.c` moves to the generic mux API.
- [Maintaining `HAND_BOARD_RAIL_COUNT` / `HAND_BOARD_MUX_COUNT` in `board_config.h` alongside arrays in `board_ctrl.c`] → Mitigated by `static_assert` inside `board_ctrl.c` plus the host contract test asserting `hand_board.rail_count == HAND_BOARD_RAIL_COUNT` and `hand_board.mux_count == HAND_BOARD_MUX_COUNT`.
- [QSTR preprocessing fails if `hand_board.h` ever pulls in SDK headers] → Kept pure C11 (`<stdbool.h>`, `<stdint.h>` only), verified by both host `cc` compilation without SDK include paths and clean `build/genhdr` firmware rebuilds.
- [`firmware/tests/run_board_contract.sh` is not yet wired into `.github/workflows/firmware.yml`] → Deferred intentionally to the CI board-matrix change so this change stays focused on the firmware refactor; documented and executed locally as part of task verification.

## Migration Plan

Drop-in internal replacement with zero external behavior change on `hand_rp2354b`. `hand` and `machine.Pin` REPL behavior, flash layout, and wire protocols remain identical; rollback is a single commit revert.
