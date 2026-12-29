# Tasks

## 1. Build wiring

- [x] 1.1 In `cmake/micropython.cmake`, add `port/machine_pin.c` and
      `port/machine_uart.c` to both `MICROPY_SOURCE_PORT` and
      `MICROPY_SOURCE_QSTR` (no other list changes, no new pico-sdk
      libraries). Verify: `grep -n "machine_pin.c\|machine_uart.c"
      cmake/micropython.cmake` shows 4 lines (2 per list).

## 2. Pin

- [x] 2.1 Create `port/machine_pin.c` as a trimmed local derivative of
      `lib/micropython/ports/rp2/machine_pin.c` (upstream MIT copyright
      header kept; only py-core + `hardware/gpio.h` headers). Scope:
      `machine_pin_type` constructible per the spec (`Pin(id, mode, pull,
      value)`), `value`/`on`/`off`/`toggle`/`init`, constants `IN`/`OUT`/
      `PULL_NONE`/`PULL_UP`/`PULL_DOWN`. No IRQ, no virtpin, no named pins,
      no OPEN_DRAIN, no port-local rp2 headers. Verify: file compiles clean
      in the build (task 4.1).
- [x] 2.2 Record the upstream constant values in the task report: quote the
      mode-constant and pull-constant lines from the rp2 sources used,
      confirming the copied values (`IN=0`, `OUT=1` at
      `ports/rp2/machine_pin.h:34-35`; `PULL_UP=1`, `PULL_DOWN=2` at
      `ports/rp2/machine_pin.c:44-45`). `PULL_NONE` is excepted (no upstream
      constant; value defined locally as `0`).
- [x] 2.3 Add `Pin` to the `machine` globals table in `port/modmachine.c`
      (`MP_ROM_PTR(&machine_pin_type)`). Verify: grep the table.

## 3. UART

- [x] 3.1 Create `port/machine_uart.c` as a trimmed local derivative of
      `lib/micropython/ports/rp2/machine_uart.c` (upstream MIT copyright
      header kept; only py-core + `hardware/uart.h` + `hardware/gpio.h`
      headers). Scope: `machine_uart_type` per the spec (`UART(id,
      baudrate=115200, timeout=1000)`), polled
      `write`/`read`/`readline`/`any`/`deinit`, default pads UART0→0/1,
      UART1→4/5. No IRQ handler, no ring buffer, no mutexes, no flow
      control. Verify: file compiles clean in the build (task 4.1).
- [x] 3.2 Record in the task report the upstream source line confirming the
      UART0/UART1 default-pad mapping copied.
- [x] 3.3 Add `UART` to the `machine` globals table in `port/modmachine.c`.
      Verify: grep the table.

## 4. Build gate

- [x] 4.1 Full clean verification: `rm -rf build/genhdr && cmake --build
      build -j` exits 0. Record FLASH/RAM sizes. Verify: exit code 0.
- [x] 4.2 Symbol check: `nm build/hand-fw.elf | grep -E "machine_(pin|uart)_type|mp_module_machine"` —
      `machine_pin_type` and `machine_uart_type` each defined exactly once,
      `mp_module_machine` still exactly once. Record addresses.
