# Proposal

## Why

`pico2` exposes exactly one serial port of its own, `swd:0`, and that port lives
behind the two debug lines: it carries bytes only while a script has switched the
function to `uart`, and it shares those pads with SWD. A bench that needs a plain,
always-on serial port on the board's own USB device — independent of the debug
lines, of the `swd`/`uart` function and of CMSIS-DAP — has none.

## What Changes

- `pico2` gains a third TinyUSB CDC ACM function on USB interfaces 6 (control)
  and 7 (data), interface string `serial:0`, bridged to hardware UART1 with
  TX on GPIO4 and RX on GPIO5. It is served from the core-0 io pump and runs in
  both `swd` and `uart` function; `swd:0` (UART0, GPIO16/17, interface 4) is
  unchanged and runs concurrently.
- `pico2`'s channel table declares `serial:0` statically as a `uart` channel on
  a `usb` endpoint of the `board` device at the interface constant the USB
  descriptor defines, so `board.describe` emits `repl:0`, `serial:0`, `swd:0` in
  locator order.
- Line coding on the new interface follows the existing DUT serial rules — 115200
  8N1 until the host sends a coding, host `SET_LINE_CODING` for bit rate, data
  bits, parity and stop bits, 5..8 data bits, 1 or 2 stop bits, none/odd/even
  parity, an unsupported value keeps the previous coding, no bit-rate ceiling, no
  flow control, best effort without drop accounting — with coding state
  independent of `swd:0`'s.
- Both `pico2` UART instances are now statically occupied (UART0 by `swd:0`,
  UART1 by `serial:0`), so a package `board`-device UART carrier on `pico2` is
  refused with the existing no-free-instance reason. `hand_rp2354b` keeps its one
  free instance, its six-interface composite and its channel table.
- Whether a board carries the second serial function is declared once in that
  board's configuration; a board that does not declare it keeps two CDC
  instances and six interfaces, so `hand_rp2354b` is unchanged externally.
- GPIO4 and GPIO5 join `pico2`'s reserved pins, so `machine.Pin` refuses them
  while the channel drives them, as it already refuses the DUT's 16 and 17.
- `doc/hardware.md` documents `pico2`'s eight-interface composite and `serial:0`.

## Capabilities

### New Capabilities

None. Every behavior belongs to an existing capability.

### Modified Capabilities

- `device-identity`: composite interface naming and numbering becomes
  board-specific — `pico2` adds the `serial:0` CDC on interfaces 6 and 7 (eight
  interfaces, 0..7), `hand_rp2354b` keeps six; neither exposes a REPL CDC.
- `mcu-target`: a board may opt into an optional second board serial function
  with one declaration, whose interface number is the header constant the
  descriptor and the channel table share; that second serial channel is driven by
  its own peripheral instance and pins, reserves those pins, and marks its
  instance used, so `pico2` refuses every package board UART carrier while
  `hand_rp2354b` keeps one free instance.
- `dut-uart-bridge`: the existing rules are scoped to the debug-line DUT
  interface, and requirements for a mode-independent board serial interface
  (byte path, line coding, no bit-rate ceiling, bounded best-effort service) are
  added.
- `swd-uart-mode`: the `swd`/`uart` function governs only the two debug lines; a
  board serial interface on other pins keeps serving in both functions.
- `micropython-machine`: a pin a board's static channel drives is a reserved id,
  so `machine.Pin(4)` and `machine.Pin(5)` are refused on `pico2`.

## Impact

- Firmware: `firmware/port/hand_usb_itf.h`, `usb_desc.h`, `usb.c`, `usb.h`,
  `tusb_config.h`, `swd_uart_bridge.c`, `swd_uart_bridge.h`, the new
  `firmware/port/board_serial_bridge.c` / `.h`, the new host-runnable checker
  `firmware/port/board_serial_bridge_check.c`,
  `firmware/boards/pico2/board_config.h`,
  `firmware/boards/pico2/board_ctrl.c`, `firmware/CMakeLists.txt` (the new
  module's source) and `firmware/cmake/test.cmake` (the new checker's target).
  `firmware/port/ctl_proto_vector_stubs.c` and every other host checker source
  are untouched.
- Documentation: `doc/hardware.md`. The READMEs change only if a `pico2` fact in
  them becomes false.
- Host Rust: none. Daemon binding is endpoint-driven and word-agnostic, so a
  `serial:0` declared on a `board` USB endpoint follows the existing
  `channel-management` rules. No protocol, fixture, IPC or host-test change.
