# Proposal

## Why

The firmware build system and hardware HALs currently hardcode a single target board (`hand_rp2354b`: 48 GPIOs, 2 MB flash, fixed `0x001EF000` flash store offsets, GPIO16/17 SWD/UART pins on `uart0` with PIO `GPIOBASE=0`, and a 160 KiB MicroPython heap) across CMake, the linker script, and multiple C translation units. Parameterizing target-board selection and low-level hardware facts behind a repository-owned per-board directory establishes the zero-behavior-change foundation required before adding generic board-control descriptors and additional RP2350-family target boards.

## What Changes

- Move the repository-owned board definition from `firmware/cmake/boards/hand_rp2354b.h` into `firmware/boards/<board>/`, pairing each target's pico-sdk board header (`<board>.h`) with a pure-C, SDK-free `board_config.h` (GPIO count, flash size, SWD/UART pins and peripheral mapping, MicroPython heap size).
- Add `firmware/cmake/board.cmake` to validate `PICO_BOARD` (defaulting to `hand_rp2354b`) against `firmware/boards/<board>/` before `pico_sdk_init()`, rejecting unknown or stock pico-sdk boards (such as `pico2`) instead of falling back, and add `firmware/CMakePresets.json` with per-board isolated build directories under `build/<board>` to prevent stale MicroPython `genhdr/` artifacts across target switches.
- Remove the two hardcoded 2 MB `PICO_FLASH_SIZE_BYTES` overrides in `firmware/CMakeLists.txt` so the target board header is the single source of truth for flash size; derive the 64 KB file-store region (`firmware/port/file_store.h`) and linker ceiling (`firmware/cmake/hand-fw.ld`) from the board's flash size minus the top 4 KB RP2350-E10 erratum sector, with compile-time assertions keeping the SDK flash size, board config, and store geometry aligned.
- Parameterize low-level hardware seams from `board_config.h`:
  - `firmware/port/hand_gpio.c`: assert `NUM_BANK0_GPIOS == HAND_BOARD_GPIO_COUNT` and use 64-bit GPIO mask helpers (`gpio_put_masked64` / `gpio_set_dir_out_masked64`) so upper-bank pads (GPIO32–47) are handled safely.
  - `firmware/src/dap/probe.h`, `probe_hal_rp2350.c`, `cap_hal_rp2350.c`: source SWCLK/SWDIO pins from `board_config.h`, select RP2350 PIO `GPIOBASE` (0 or 16) from the pin range, use 64-bit PIO pin-mask writes, and assert `SWDIO == SWCLK + 1` for `HAND_DAP_DIAGNOSTIC_CAPTURE`.
  - `firmware/port/swd_uart_hw_rp2350.c`: source DUT UART instance (`uart0`/`uart1`), TX/RX pins, and pin function (`GPIO_FUNC_UART` / `GPIO_FUNC_UART_AUX`) from `board_config.h`.
  - `firmware/src/main.c`: size the MicroPython GC heap from `HAND_BOARD_MP_HEAP_SIZE`.
- Runtime behavior, MicroPython APIs (`hand` / `machine`), control-link protocol, USB identity, and flash layout bytes on `hand_rp2354b` remain unchanged. Board-control descriptors (`rails` / `mux` tables), generic `hand` module APIs, additional target boards, and CI build matrices are explicitly out of scope and deferred to subsequent changes.

## Capabilities

### New Capabilities

<!-- None: this change parameterizes existing firmware target and hardware-layout capabilities without introducing a new user-facing capability. -->

### Modified Capabilities

- `mcu-target`: generalize from a single hardcoded RP2354B target to repository-owned per-board target definitions under `firmware/boards/<board>/` selected by `PICO_BOARD`, strictly refusing fallback to pico-sdk built-in boards while keeping `hand_rp2354b` as the default RP2354B target.
- `flash-layout`: define the 64 KB data region and top 4 KB RP2350-E10 erratum reservation relative to the configured target board's flash size (`FLASH_SIZE - 68 KB` ceiling), rather than hardcoding 2 MB literals.
- `file-store`: define the two catalog sectors and fourteen data sectors relative to the reserved 64 KB data region from `flash-layout`, rather than hardcoding 2 MB offsets `0x001EF000`–`0x001FEFFF`.
- `dut-uart-bridge`: reference the target board's configured DUT receive and transmit lines rather than hardcoding GPIO17 and GPIO16.

## Impact

- **Build system**: `firmware/CMakeLists.txt`, `firmware/cmake/board.cmake` (new), `firmware/cmake/dap.cmake`, `firmware/cmake/hand-fw.ld`, `firmware/CMakePresets.json` (new), `firmware/boards/hand_rp2354b/hand_rp2354b.h` (moved from `firmware/cmake/boards/hand_rp2354b.h`), `firmware/boards/hand_rp2354b/board_config.h` (new).
- **Firmware sources**: `firmware/port/file_store.h`, `firmware/port/store_flash.c`, `firmware/port/hand_gpio.c`, `firmware/port/swd_uart_hw_rp2350.c`, `firmware/src/dap/probe.h`, `firmware/src/dap/probe_hal_rp2350.c`, `firmware/src/dap/cap_hal_rp2350.c`, `firmware/src/main.c`.
- **Host / CI / Protocols**: no changes to `host/`, `openspec/fixtures/`, `.github/workflows/firmware.yml` (`-DPICO_BOARD=hand_rp2354b` continues to work unchanged), MicroPython `hand`/`machine` APIs, or USB/DAP identity surfaces.
