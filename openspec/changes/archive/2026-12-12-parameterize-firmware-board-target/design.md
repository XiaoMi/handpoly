# Design

## Context

See `proposal.md` for motivation and scope. Current codebase facts shaping this design:

- `firmware/CMakeLists.txt` currently defaults `PICO_BOARD` to `hand_rp2354b`, sets `PICO_BOARD_HEADER_DIRS` to `firmware/cmake/boards`, and overrides `PICO_FLASH_SIZE_BYTES` to `(2 * 1024 * 1024)` twice (once as a CMake variable before `pico_sdk_init()` and once via `target_compile_definitions`).
- `lib/pico-sdk/cmake/generic_board.cmake` resolves `<PICO_BOARD>.h` by searching `PICO_BOARD_HEADER_DIRS` and appending the SDK's own `boards/` directory last, then executes `pico_board_cmake_set()` / `pico_board_cmake_set_default()` entries from the resolved header. Without an explicit pre-check, passing `-DPICO_BOARD=pico2` silently falls back to the SDK's built-in header.
- `firmware/cmake/micropython.cmake` preprocesses `MICROPY_SOURCE_QSTR` files (including `port/modhand.c` and `port/machine_pin.c`) **without** pico-sdk include directories, and caches generated qstr headers in `build/genhdr/`. Any shared header included from pure-C or MicroPython port files must stay free of pico-sdk headers.
- `firmware/port/file_store.h` is pure C11 with no SDK headers and currently hardcodes `0x001EF000`–`0x001FF000`; `firmware/cmake/hand-fw.ld` hardcodes `ASSERT(__flash_binary_end <= 0x101EF000, ...)`.
- `firmware/src/dap/probe.h`, `probe_hal_rp2350.c`, `cap_hal_rp2350.c`, and `firmware/port/swd_uart_hw_rp2350.c` independently hardcode GPIO16/17, `uart0`, `GPIO_FUNC_UART`, PIO `GPIOBASE=0`, and 32-bit pin masks (`1U << pin`). `firmware/port/hand_gpio.c` hardcodes `static_assert(NUM_BANK0_GPIOS == 48)` and 32-bit `gpio_put_masked` / `gpio_set_dir_out_masked`. `firmware/src/main.c` hardcodes `heap[160 * 1024]`.
- `firmware/src/dap/dap_query.c` (compiled into static library `hand-dap` in `firmware/cmake/dap.cmake`) includes `probe.h`.

## Goals / Non-Goals

**Goals:**

- Isolate all per-board build and low-level hardware facts under `firmware/boards/<board>/`, strictly validated at CMake configure time.
- Keep `board_config.h` 100% pure C (no pico-sdk or MicroPython headers) so pure-C modules and QSTR preprocessing remain SDK-free.
- Eliminate every hardcoded 2 MB flash offset, GPIO16/17 literal, `uart0` literal, PIO `GPIOBASE=0` assumption, 32-bit GPIO/PIO pin mask, and 160 KiB heap literal from shared firmware code.
- Produce functionally identical firmware and identical flash layout (`0x001EF000`–`0x001FEFFF`) for `hand_rp2354b` without changing MicroPython APIs, host code, or CI workflow syntax.

**Non-Goals:**

- Parameterizing power-rail/mux control tables or changing `hand_ctrl.c`, `modhand.c`, or `machine_pin.c` (handled in follow-up changes).
- Adding a second concrete target board or converting `.github/workflows/firmware.yml` to a board matrix (handled in follow-up changes).
- Changing `device-identity`, `control-link-protocol`, or `host/` crates.
- Supporting non-RP2350 MCU families (RP2040 or other vendors).

## Decisions

### D1 - Per-board directory `firmware/boards/<board>/` splits SDK header and pure-C `board_config.h`

Each target board owns a directory `firmware/boards/<board>/` containing:

- `<board>.h`: the pico-sdk board header (moved from `firmware/cmake/boards/hand_rp2354b.h`), carrying chip-level SDK facts (`PICO_PLATFORM`, `PICO_RP2350A`, `PICO_BOOT_STAGE2_CHOOSE_*`, `PICO_FLASH_SPI_CLKDIV`, `PICO_FLASH_SIZE_BYTES`, `PICO_RP2350_A2_SUPPORTED`).
- `board_config.h`: pure-C compile-time constants (zero SDK/MicroPython headers) consumed by shared firmware modules:
  - `HAND_BOARD_ID` (`"hand_rp2354b"`)
  - `HAND_BOARD_GPIO_COUNT` (`48U`)
  - `HAND_BOARD_FLASH_SIZE_BYTES` (`2U * 1024U * 1024U`)
  - `HAND_BOARD_MP_HEAP_SIZE` (`160U * 1024U`)
  - `HAND_BOARD_SWCLK_PIN` (`16U`), `HAND_BOARD_SWDIO_PIN` (`17U`)
  - `HAND_BOARD_DUT_UART_INDEX` (`0U` for `uart0`, `1U` for `uart1`)
  - `HAND_BOARD_DUT_UART_TX_PIN` (`16U`), `HAND_BOARD_DUT_UART_RX_PIN` (`17U`)
  - `HAND_BOARD_DUT_UART_USE_AUX` (`0U` for `GPIO_FUNC_UART`, `1U` for `GPIO_FUNC_UART_AUX`)
- Optional `board.cmake`: per-board CMake hook (not needed for `hand_rp2354b`, supported by `cmake/board.cmake` when present).

Both files are C/H files under the repository's formatting contract: the root `.clang-format` C view is normative for the dual CMake/C `<board>.h` (the one-line `pico_board_cmake_set(...)` contract survives formatting, verified on `hand_rp2354b`), and `.githooks/pre-commit` carries no board-header exemption — the exemption for the deleted `firmware/cmake/boards/` location is removed together with the move.

Alternatives rejected:
- Putting board wiring macros inside `<board>.h`: forces SDK-free headers (`file_store.h`, `probe.h`) and QSTR-scanned files to depend on pico-sdk header search paths.
- Defining wiring macros as CMake `target_compile_definitions`: scatters board facts across CMake files and obscures pin definitions during C code review.

### D2 - Keep `PICO_BOARD` as the single selector, strictly validated in `firmware/cmake/board.cmake`

`firmware/cmake/board.cmake` is included in `firmware/CMakeLists.txt` **before** `include(${HAND_FW_PATH}/lib/pico-sdk/pico_sdk_init.cmake)`:

1. Defaults `PICO_BOARD` to `hand_rp2354b` (`CACHE STRING`).
2. Resolves `HAND_BOARD_DIR` to `${HAND_FW_PATH}/boards/${PICO_BOARD}` and fails configure with `FATAL_ERROR` (listing discovered subdirectories under `firmware/boards/`) if either `${PICO_BOARD}.h` or `board_config.h` is missing. This runs before `pico_sdk_init.cmake` invokes `generic_board.cmake`, preventing fallback to stock pico-sdk boards like `pico2`.
3. Sets `PICO_BOARD_HEADER_DIRS` to `${HAND_BOARD_DIR}` (plain `set()`, which survives `generic_board.cmake`'s `FORCE` cache write), and unsets the `PICO_BOARD`, `PICO_BOARD_HEADER_DIRS` and `PICO_BOARD_CMAKE_DIRS` environment variables, which `pico_pre_load_platform.cmake` and `generic_board.cmake` would otherwise read ahead of the repository's own settings.
4. Defines `hand_board_assert_resolved()`, which `firmware/CMakeLists.txt` calls immediately after `include(${HAND_FW_PATH}/lib/pico-sdk/pico_sdk_init.cmake)`: it fails configure with `FATAL_ERROR` unless the board header `generic_board.cmake` resolved (`PICO_BOARD_HEADER_FILE`) is exactly `${HAND_BOARD_DIR}/${PICO_BOARD}.h`, so an environment hijack or a stock-board fallback cannot survive configure.
5. After targets are created, adds `${HAND_BOARD_DIR}` to `target_include_directories` of both `hand-fw` and `hand-dap` (needed because `dap_query.c` includes `probe.h`).

`firmware/CMakePresets.json` defines a `hand_rp2354b` configure/build preset with `"binaryDir": "${sourceDir}/../build/${presetName}"` (covered by `/build/` in `.gitignore`), giving clean per-board build directories so target switches never encounter stale `build/genhdr/qstr` files while preserving plain `cmake -S firmware -B build` for `AGENTS.md` and CI. The preset sets no `PICO_NO_PICOTOOL`: with picotool >= 2.3.0 on PATH the preset build produces `hand-fw.uf2`; CI passes `-DPICO_NO_PICOTOOL=1` explicitly on the command line (a command-line `-D` overrides preset `cacheVariables`). A host without picotool gets the SDK default behavior (picotool fetched from git at configure time), so installing picotool is the expected developer setup.

Alternatives rejected:
- Adding a separate `HAND_BOARD` variable mapped to `PICO_BOARD`: creates two cache variables that can disagree if a caller passes `-DPICO_BOARD=...`, and breaks `.github/workflows/firmware.yml` unnecessarily.

### D3 - Single-source flash size in `<board>.h`; derive file-store offsets and linker ceiling

- Remove both hardcoded `(2 * 1024 * 1024)` overrides from `firmware/CMakeLists.txt`. In `firmware/boards/hand_rp2354b/hand_rp2354b.h`, change `pico_board_cmake_set_default(PICO_FLASH_SIZE_BYTES, ...)` to `pico_board_cmake_set(PICO_FLASH_SIZE_BYTES, (2 * 1024 * 1024))` so a command-line cache value cannot silently diverge from the board's flash die, while keeping `#ifndef PICO_FLASH_SIZE_BYTES` / `#define PICO_FLASH_SIZE_BYTES (2 * 1024 * 1024)` for C compilation.
- `firmware/port/file_store.h` includes `"board_config.h"` (still SDK-free) and derives every store address from `HAND_BOARD_FLASH_SIZE_BYTES`:
  - `HAND_STORE_ERRATUM_BYTES` = `4096u` (top 4 KB RP2350-E10 sector)
  - `HAND_STORE_CATALOG_SECTORS` = `2u`, `HAND_STORE_DATA_SECTORS` = `14u` (64 KB total)
  - `HAND_STORE_END_ADDR` = `HAND_BOARD_FLASH_SIZE_BYTES - HAND_STORE_ERRATUM_BYTES`
  - `HAND_STORE_CATALOG_A_ADDR` = `HAND_STORE_END_ADDR - ((HAND_STORE_CATALOG_SECTORS + HAND_STORE_DATA_SECTORS) * HAND_STORE_SECTOR_SIZE)`
  - `HAND_STORE_CATALOG_B_ADDR` = `HAND_STORE_CATALOG_A_ADDR + HAND_STORE_SECTOR_SIZE`
  - `HAND_STORE_DATA_ADDR` = `HAND_STORE_CATALOG_A_ADDR + (HAND_STORE_CATALOG_SECTORS * HAND_STORE_SECTOR_SIZE)`
- `firmware/port/store_flash.c` (device TU with SDK headers) adds `static_assert` checks verifying:
  - `PICO_FLASH_SIZE_BYTES == HAND_BOARD_FLASH_SIZE_BYTES`
  - `HAND_BOARD_FLASH_SIZE_BYTES >= (68u * 1024u)` and sector alignment
  - `(HAND_BOARD_FLASH_SIZE_BYTES - HAND_STORE_CATALOG_A_ADDR) == (68u * 1024u)` (matches the linker script)
- `firmware/cmake/hand-fw.ld` replaces `0x101EF000` with:
  ```ld
  ASSERT(__flash_binary_end <= ORIGIN(FLASH) + LENGTH(FLASH) - (68 * 1024),
         "image reaches into the reserved flash data region")
  ```
  `ORIGIN(FLASH)` and `LENGTH(FLASH)` come from `pico_flash_region.ld` included by `memmap_default.incl`, which pico-sdk generates from `PICO_FLASH_SIZE_BYTES`. For 2 MB `hand_rp2354b`, this evaluates identically to `0x101EF000`.

Alternatives rejected:
- Generating `hand-fw.ld` via `configure_file()` from a `.ld.in` template: adds a build-time generated linker script when GNU `ld` already provides `ORIGIN(FLASH)` and `LENGTH(FLASH)` directly from the SDK's flash region.

### D4 - 64-bit GPIO/PIO mask hygiene and automatic RP2350 PIO `GPIOBASE`

- `firmware/port/hand_gpio.c` includes `"board_config.h"`, pins `static_assert(NUM_BANK0_GPIOS == HAND_BOARD_GPIO_COUNT, ...)`, and switches `hand_pin_level_pair` / `hand_pin_drive_pair` from 32-bit `1u << pin` + `gpio_put_masked` / `gpio_set_dir_out_masked` to 64-bit `1ULL << pin` + `gpio_put_masked64` / `gpio_set_dir_out_masked64` so pins in 32–47 cannot trigger shift UB or mask truncation.
- `firmware/src/dap/probe.h` includes `"board_config.h"` and maps `HAND_DAP_SWCLK_PIN` and `HAND_DAP_SWDIO_PIN` to `HAND_BOARD_SWCLK_PIN` and `HAND_BOARD_SWDIO_PIN`.
- `firmware/src/dap/probe_hal_rp2350.c` and `firmware/src/dap/cap_hal_rp2350.c` remove local hardcoded `16U`/`17U` literals and compute the required RP2350 PIO GPIO base at compile time:
  ```c
  #define HAND_PIO_GPIO_BASE \
      ((HAND_BOARD_SWCLK_PIN >= 32U || HAND_BOARD_SWDIO_PIN >= 32U) ? 16U : 0U)
  ```
  Compile-time `static_assert`s enforce:
  - Both pins `< NUM_BANK0_GPIOS`.
  - If `HAND_PIO_GPIO_BASE == 16U`, both pins `>= 16U` (RP2350 PIO `GPIOBASE` supports only 0 for 0–31 or 16 for 16–47).
  - In `cap_hal_rp2350.c`, `HAND_BOARD_SWDIO_PIN == HAND_BOARD_SWCLK_PIN + 1U` because `cap.pio` reads both lines via `in pins, 2` from `in_base = SWCLK`.
- `probe_hal_rp2350.c` replaces `pio_sm_set_pins_with_mask(probe_pio, probe_sm, 0U, 1U << HAND_DAP_SWCLK_PIN)` with `pio_sm_set_pins_with_mask64(probe_pio, probe_sm, 0ULL, 1ULL << HAND_DAP_SWCLK_PIN)` so SWCLK pads >= 32 are cleared without 32-bit mask overflow.

### D5 - Pure-integer DUT UART mapping and configurable heap size

- `firmware/port/swd_uart_hw_rp2350.c` includes `"board_config.h"`, asserts `HAND_BOARD_DUT_UART_INDEX <= 1U`, `HAND_BOARD_DUT_UART_USE_AUX <= 1U`, and TX/RX pins `< NUM_BANK0_GPIOS`, and maps them to `uart0`/`uart1` and `GPIO_FUNC_UART`/`GPIO_FUNC_UART_AUX`.
- `firmware/src/main.c` includes `"board_config.h"` and declares `static char heap[HAND_BOARD_MP_HEAP_SIZE];`.

## Risks / Trade-offs

- [Duplicate flash size declaration in `<board>.h` and `board_config.h`] → Mitigated by a compile-time `static_assert(PICO_FLASH_SIZE_BYTES == HAND_BOARD_FLASH_SIZE_BYTES)` in `store_flash.c`; any drift fails compilation immediately.
- [Linker script `68 * 1024` constant vs `file_store.h` derived offset] → Mitigated by a compile-time `static_assert((HAND_BOARD_FLASH_SIZE_BYTES - HAND_STORE_CATALOG_A_ADDR) == (68u * 1024u))` in `store_flash.c`.
- [RP2350A (30-pad) builds where `PICO_PIO_USE_GPIO_BASE` is 0] → On 30-pad builds `HAND_BOARD_SWCLK_PIN`/`SWDIO_PIN` must be `< 30`, so `HAND_PIO_GPIO_BASE` evaluates to `0U`, and `pio_set_gpio_base(pio, 0U)` / `pio_sm_set_pins_with_mask64` remain valid in pico-sdk 2.3.1 (verified at build time against the pinned submodule).
- [`gpio_put_masked64` / `gpio_set_dir_out_masked64` paired writes spanning GPIO 31 and 32] → On RP2350B, GPIO 0–31 and 32–47 sit in separate SIO registers (`gpio_out` vs `gpio_hi_out`); this change only fixes 32-bit UB/truncation for pads >= 32, and cross-bank atomicity validation for multi-pin mux descriptors will be enforced in the follow-up board-descriptor change.
- [Switching `PICO_BOARD` in a reused build directory can leave stale `build/genhdr/qstr`] → Mitigated by `CMakePresets.json` placing each board in `build/<board>` and documenting clean builds in tasks.

## Migration Plan

Zero behavioral or data migration on `hand_rp2354b`: the built ELF/UF2 uses the exact same flash region (`0x10000000`–`0x101FFFFF`), data region (`0x001EF000`–`0x001FEFFF`), pins (GPIO16/17), UART (`uart0`), and heap (160 KiB). Existing reflashing (`picotool` / BOOTSEL) preserves stored files unchanged, and rollback is a single revert.
