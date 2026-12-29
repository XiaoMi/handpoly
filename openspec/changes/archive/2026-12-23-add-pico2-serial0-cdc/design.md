# Design

## Context

See proposal.md — Why, and the scope the human settled. The current state that
shapes the approach:

- `port/hand_usb_itf.h` declares the interface numbers (control CDC 0, reset 2,
  DAP 3, DUT UART 4, count 6) and needs no SDK header; `port/usb_desc.h` lays out
  the configuration descriptor from `HAND_USB_CDC_COUNT` (2) and asserts
  `HAND_USB_CDC_COUNT <= CFG_TUD_CDC`; `port/tusb_config.h` sets `CFG_TUD_CDC 2`
  and `port/usb.c` asserts `CFG_TUD_CDC == HAND_USB_CDC_COUNT`. Every board
  shares all three files.
- `port/swd_uart_bridge.c` holds one DUT bridge in file-level state (`coding`,
  `lent`, `port_open`, a `dut_port` built from `HAND_BOARD_DUT_UART_*`), gated by
  `hand_mode_is_uart()` and by lend/reclaim, plus a separate per-stream bridge
  (`hand_uart_bridge_stream_*`) for control-endpoint channels. The CDC host side
  is four callbacks (`hand_uart_host_t`) that `port/usb.c` supplies for CDC
  instance 1 and pumps from `hand_ctl_poll()`.
- `port/swd_uart_hw_rp2350.c` keys everything by peripheral index
  (`enabled[2]`, `instance_of()`, one `rx_port`/`rx_stream` for the stream IRQ),
  so one PL011 serves one port at a time — which is why `serial:0` needs its own
  instance and why the human ruled UART1 on GPIO4/GPIO5.
- `port/chan_carrier.c` marks an instance used for every table entry with
  `peripheral != NULL && uart_index < 2`, and refuses a carrier with
  `no uart instance is free: both are in use`.
- `port/hand_ctrl.c`'s `hand_pin_id_status()` reserves a board's declared
  `reserved_pins`, rails, muxes and applied carrier pins; the archived
  `carry-channels-on-control-link` task 3.4 put a static board UART channel's
  pins (`uart:0`, UART1, GPIO4/5 on `pico2`) into `reserved_pins` "so
  `machine.Pin` refuses them while the UART drives them, as it does the DUT's
  `16`/`17`".
- `firmware/cmake/test.cmake` compiles `ctl_proto.c`, `swd_uart_bridge.c`,
  `stream_buf.c`, the stubs and two checkers on the host with `-I <board dir>`;
  the checkers carry their own channel table, so the pinned vectors do not move
  when a board's table changes.

## Goals / Non-Goals

**Goals:**

- A third CDC function that exists only where a board declares it, with one
  declaration driving the descriptor, the interface count, the compiled CDC
  count and the channel table.
- A bridge that shares the hardware seam and the coding rules with the DUT
  bridge, holds no mode or lend state, and cannot disturb `swd:0`.
- A carrier capacity on `pico2` that follows from the table through the
  mechanism that already exists, and a focused host-runnable check for the new
  bridge's logic.

**Non-Goals:**

- Any change to `hand_rp2354b`'s descriptor, channels or carrier capacity.
- Any change to `swd:0`, to the `swd`/`uart` function, or to the DUT bridge's
  behavior.
- A host Rust change, a protocol or fixture change, a REPL CDC, a control-link
  stream for `serial:0`, or a PIO UART.

## Decisions

### D1 — One board declaration for presence, one header constant for the number

`firmware/boards/pico2/board_config.h` declares that the board carries a second
board serial function (`HAND_BOARD_SERIAL0_CDC 1`). `port/hand_usb_itf.h`
includes `board_config.h`, defaults the declaration to `0` for a board that does
not state it, declares `HAND_USB_ITF_SERIAL` (`6U`) unconditionally — beside
`HAND_USB_ITF_UART`, so every board's build and every host checker sees the same
constant — and derives only `HAND_USB_ITF_COUNT` (`8U` when declared, `6U`
otherwise) from the declaration; `port/tusb_config.h` derives `CFG_TUD_CDC`
from the same declaration. The descriptor and the `pico2` table entry both name
`HAND_USB_ITF_SERIAL`, so the number lives in one place. The alternative — a
second descriptor array per board — would be a second hand-maintained table of
interface numbers, which `mcu-target` forbids.

### D2 — The third CDC row is descriptor data, not new machinery

`port/usb_desc.h` gains `HAND_USB_CDC_SERIAL` (2) and `HAND_USB_CDC_COUNT` from
D1, one more `TUD_CDC_DESCRIPTOR` row at `HAND_USB_ITF_SERIAL` with the next free
endpoints (notification `0x88`, OUT `0x07`, IN `0x89`) and a new string index
carrying `serial:0`; `port/usb.c` adds the string and keeps its existing asserts
(`CFG_TUD_CDC == HAND_USB_CDC_COUNT`, descriptor length, endpoint and interface
non-collision). No MS OS 2.0 change: the operating system's own CDC ACM driver
binds the new function on every platform, as it already does for interfaces 4/5.

### D3 — A separate small bridge module, not a second copy of the DUT bridge

The DUT bridge's state is file-level and mode-gated; parameterizing it would put
`swd:0`'s path at risk for no gain. A new small module
(`firmware/port/board_serial_bridge.c` / `.h`) owns one bridge: it enables its
port once at boot with the default coding, applies a coding the host sends,
and pumps bounded rounds through a `hand_uart_host_t` — all through
`hand_uart_hw_*`, with no `hand_mode_*`, lend, reclaim or settle call anywhere in
it. The pump returns `bool` work like `hand_uart_bridge_pump()`, so the io loop
stays awake while bytes move instead of sleeping a tick and risking FIFO overrun
at high bit rates. `port/usb.c` supplies the four callbacks for CDC instance 2
and ORs the module's pump result into `work` inside `hand_ctl_poll()` beside
`hand_uart_bridge_pump()`;
`tud_cdc_line_coding_cb` gains one branch for that instance. The module's
surface is three entry points — `hand_board_serial_boot()` (called from
`hand_usb_init()`, which `main.c` already runs before the io task starts, so no
file outside the change's boundary is edited),
`hand_board_serial_pump(const hand_uart_host_t *)` and
`hand_board_serial_coding(const hand_uart_coding_t *)`.

The module is compiled on every board — `firmware/CMakeLists.txt` lists it
unconditionally — and reads no board macro: on a board whose table holds no
matching entry (`hand_rp2354b`) its boot step enables nothing and its pump
returns without work, so `hand_rp2354b` stays externally unchanged while the
same object code carries the bridge.

### D4 — The bridge finds its port through the descriptor constant

The module takes its `hand_uart_hw_port_t` from the table entry whose endpoint is
`usb` **and** whose device is `board` **and** whose interface is
`HAND_USB_ITF_SERIAL`, never from the locator word and never from the interface
number alone: `hand_rp2354b` declares `serial:3` at interface `6` on the
`attached` CH344 device, which must not match. The descriptor constant stays the
single source of the interface number, and a board that declares no such entry
serves nothing — boot enables no port, the pump does no work.

### D5 — Coding rules are shared; coding state is not

`hand_uart_coding_accept()` keeps the DUT store and behavior; the rules it
applies move into one pure predicate in `swd_uart_bridge.c` that both the DUT
path and the new module call. The new module keeps its own coding and its own
version counter, so a host coding on one interface never reprograms the other,
and an unsupported value leaves that interface's previous coding in effect. No
bit-rate ceiling is added: the rules stay exactly the ones `dut-uart-bridge`
states for the DUT interface.

### D6 — Carrier capacity follows from the table

The `pico2` entry sets `.peripheral` (UART1), `.uart_index 1`, `.tx_pin 4`,
`.rx_pin 5`, `.uart_aux 0`, so `chan_carrier.c`'s existing `instance_used[]` loop
marks instance 1 used and no file in `chan_carrier.c` changes. Both instances
being taken, a package board UART carrier on `pico2` is refused with the reason
that already exists. `hand_rp2354b`'s CH344 entries carry no peripheral, so its
one free instance is untouched.

### D7 — GPIO4 and GPIO5 are reserved pins on `pico2`

`pico2`'s `hand_reserved_pins` gains 4 and 5 (its count assertion moves from six
to eight), following the archived precedent for exactly this pin pair: while a
static channel drives a pad, `machine.Pin` refuses it and a carrier naming it is
refused naming the pin and its reservation. `swd:0`'s 16/17 already work this
way. The `mcu-target` scenario that named `tx 4`/`rx 5` on `pico2` as free pins
becomes false and moves to a board where such pins exist.

### D8 — One focused host-runnable check, wired into `hand-test`

`firmware/port/board_serial_bridge_check.c` defines its own fixture
`hand_channels` / `hand_channel_count` — a `serial:0` entry on `usb`/`board` at
`HAND_USB_ITF_SERIAL` with `.peripheral` set, `uart_index 1`, `tx_pin 4`,
`rx_pin 5` — and its own minimal fakes for `hand_uart_hw_*` and
`hand_mode_is_uart()`, so it needs neither `firmware/boards/pico2/board_ctrl.c`
(which no host checker links) nor `ctl_proto_vector_stubs.c`. Verified on this
tree: `swd_uart_bridge.c` + `stream_buf.c` + a checker with local fakes links
and runs with `cc -std=c11 -Wall`, while `ctl_proto_vector_stubs.c` cannot join
that link (it needs `hand_ctl_proto_feed` from `ctl_proto.c` and duplicates every
`hand_uart_hw_*` fake), so that file stays unchanged.

The fakes record the port index and pins of every hardware call, the coding of
the last enable/apply, the bytes handed to `hand_uart_hw_tx_put`, a scripted RX
source for `hand_uart_hw_rx_read`, and a call count for `hand_mode_is_uart()`;
the checker also supplies the module's `hand_uart_host_t` and records what it
writes to the host. It asserts: boot enables instance 1 on pins 4/5 with 115200
8N1 and attaches it, and never disables or detaches it; an accepted coding is
applied to that port and `hand_uart_coding()` — the DUT store — is untouched; a
rejected coding leaves the module's coding in effect and adds no apply; host
bytes reach the recorded TX bytes in order and scripted RX bytes reach the host
in order while the port is open, and RX bytes arriving while the host port is
closed are dropped; every recorded hardware call used instance 1 and pins 4/5;
`hand_mode_is_uart()` is never called. The same source builds and runs for both
boards, so both `hand-test` targets run the same assertions.

The descriptor layout gets no host test — `usb_desc.h` needs the TinyUSB headers
— and is covered by the two board builds' compile-time asserts instead.

## Risks / Trade-offs

- [A third CDC instance costs RAM: two more 256-byte FIFOs plus endpoint
  buffers] → the link already prints memory usage; the build task records it, and
  a board that cannot fit it fails at link time rather than silently.
- [A lookup by interface number alone would match `hand_rp2354b`'s CH344
  `serial:3` at interface 6] → D4 requires `usb` **and** `board` **and**
  `HAND_USB_ITF_SERIAL`, and the checker's fixture covers the board-device entry
  only.
- [A second bridge in the io pump lengthens one pass] → each bridge keeps its
  own bounded round budget, as the DUT bridge does; nothing waits.
- [`pico2` loses package board UART carriers] → deliberate and human-accepted;
  the refusal names the peripheral and that no instance is free, and
  `hand_rp2354b` is unaffected.
- [`machine.Pin(4)`/`machine.Pin(5)` become refused on `pico2`] → deliberate
  (D7); a script that drove those pads now raises `ValueError` naming the id as
  reserved.
- [Extracting the shared coding predicate touches `swd:0`'s file] → the DUT
  store, its accept path and its spec'd behavior are unchanged; `hand-test` and
  the board run cover it.
- [The new checker reuses the vector stubs, which could drift] → it compiles the
  same source list as the existing checkers, so a stub change breaks it at build
  time rather than silently.

## Migration Plan

Firmware only; the host needs no change and no package, fixture or protocol
moves. A board is updated by flashing its UF2. Rolling back is a revert plus a
reflash: a `pico2` flashed with the old image enumerates two CDC ports and
declares `repl:0` and `swd:0` again, and a package board carrier becomes
applicable again.
