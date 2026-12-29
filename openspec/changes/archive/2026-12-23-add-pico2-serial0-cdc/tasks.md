# Tasks

## 1. The board-declared third CDC function

- [x] 1.1 Declare presence once and the interface number once: add
      `HAND_BOARD_SERIAL0_CDC` (`1`) to `firmware/boards/pico2/board_config.h`;
      in `firmware/port/hand_usb_itf.h` include `board_config.h`, default the
      declaration to `0` for a board that does not state it, declare
      `HAND_USB_ITF_SERIAL` (`6U`) unconditionally beside `HAND_USB_ITF_UART`,
      and derive only `HAND_USB_ITF_COUNT` (`8U` when declared, `6U` otherwise)
      from the declaration, with `_Static_assert`s that `HAND_USB_ITF_SERIAL`
      equals no other function's interface and that a declaring board's count
      covers both of its interfaces.
      Verify: `cmake -S firmware -B build/pico2 -DPICO_BOARD=pico2 && cmake --build build/pico2 -j` and `cmake -S firmware -B build/hand_rp2354b -DPICO_BOARD=hand_rp2354b && cmake --build build/hand_rp2354b -j` both succeed; `cc -E -dM -x c -I firmware/port -I firmware/boards/pico2 -include hand_usb_itf.h /dev/null | grep -wE "define HAND_USB_ITF_(CDC_CTL|RESET|DAP|UART|SERIAL|COUNT)"` prints `HAND_USB_ITF_SERIAL (6U)` and `HAND_USB_ITF_COUNT (8U)`; the same command with `-I firmware/boards/hand_rp2354b` prints `HAND_USB_ITF_SERIAL (6U)` and `HAND_USB_ITF_COUNT (6U)`.
- [x] 1.2 Build the third CDC row from that declaration: in
      `firmware/port/tusb_config.h` derive `CFG_TUD_CDC` from
      `HAND_BOARD_SERIAL0_CDC`; in `firmware/port/usb_desc.h` add
      `HAND_USB_CDC_SERIAL` (`2U`), `HAND_USB_CDC_COUNT` and one
      `TUD_CDC_DESCRIPTOR` row at `HAND_USB_ITF_SERIAL` with the next free
      endpoints (notification `0x88`, OUT `0x07`, IN `0x89`), a string index and
      the name `serial:0`, keeping the descriptor-length, CDC-count and
      interface-collision asserts; add the string to `desc_str[]` in
      `firmware/port/usb.c` and keep `CFG_TUD_CDC == HAND_USB_CDC_COUNT` asserted.
      Verify: both builds of 1.1 succeed; `cc -E -dM -x c -I firmware/port -I firmware/boards/pico2 -include tusb_config.h /dev/null | grep -w "define CFG_TUD_CDC"` prints `(3)` while the same command with `-I firmware/boards/hand_rp2354b` prints `(2)`; `arm-none-eabi-nm -S build/pico2/hand-fw-pico2.elf | grep -w hand_usb_config_desc` and `arm-none-eabi-nm -S build/hand_rp2354b/hand-fw-hand_rp2354b.elf | grep -w hand_usb_config_desc` report two sizes differing by exactly one `TUD_CDC_DESCRIPTOR` row (record both numbers; if a toolchain emits no such symbol, record that and rely on the build's descriptor-length assert).
- [x] 1.3 Keep the host-side vector checks green under the new board macros.
      Verify: `cmake --build build/pico2 --target hand-test && cmake --build build/hand_rp2354b --target hand-test` both succeed and print `matches` for every pinned vector.

## 2. The board serial bridge

- [x] 2.1 Move the line-coding rules into one pure predicate in
      `firmware/port/swd_uart_bridge.c` / `.h` that `hand_uart_coding_accept()`
      applies to the DUT store unchanged. The predicate reads the RAW TinyUSB
      `cdc_line_coding_t` fields and SHALL keep today's four conditions exactly:
      `bit_rate == 0U` refused; `data_bits < 5U || data_bits > 8U` refused;
      `stop_bits != 0U && stop_bits != 2U` refused (`0` is one stop bit, `1` is
      1.5 and is refused, `2` is two stop bits — do NOT re-encode this to
      `1..2`); `parity > 2U` refused (`0` none, `1` odd, `2` even; mark `3` and
      space `4` are refused). No bit-rate ceiling is added, and `swd:0`'s accepted
      and refused sets and stored coding stay byte-for-byte what they are today.
      Verify: `cmake --build build/pico2 -j && cmake --build build/hand_rp2354b -j` succeed, `cmake --build build/pico2 --target hand-test && cmake --build build/hand_rp2354b --target hand-test` pass, and `grep -n "bit_rate == 0U\|data_bits < 5U\|stop_bits != 0U\|parity > 2U" firmware/port/swd_uart_bridge.c` shows all four conditions still present.
- [x] 2.2 Add `firmware/port/board_serial_bridge.c` and `.h`, listed
      unconditionally in `firmware/CMakeLists.txt` so it compiles on every
      board: `hand_board_serial_boot()` finds its port from the table entry whose
      endpoint is `usb` **and** whose device is `board` **and** whose interface
      is `HAND_USB_ITF_SERIAL` — never from the locator word and never from the
      interface number alone, because `hand_rp2354b` declares `serial:3` at
      interface `6` on the `attached` CH344 device — and, when no entry matches,
      enables nothing and returns; otherwise it enables and attaches that port
      once at boot with 115200 8N1. `hand_board_serial_pump(const
      hand_uart_host_t *)` moves bounded rounds and returns `bool` `work` —
      `true` iff at least one UART RX byte or host TX byte was moved in the
      round, `false` on no work or when not `serial_present` — matching the DUT
      bridge's work accounting so the io loop does not sleep a tick while bytes
      flow. `hand_board_serial_coding(const
      hand_uart_coding_t *)` validates through the 2.1 predicate and applies an
      accepted coding to that port only. The module calls no `hand_mode_*`, lend,
      settle or reclaim function and reads no board macro.
      Verify: `cmake --build build/pico2 -j && cmake --build build/hand_rp2354b -j` succeed (the module compiles on both boards), `grep -nE "hand_mode|_lend|_settle|_reclaim" firmware/port/board_serial_bridge.c firmware/port/board_serial_bridge.h` prints nothing, and `grep -n "HAND_DEVICE_BOARD" firmware/port/board_serial_bridge.c` shows the lookup requiring the board device.
- [x] 2.3 Wire CDC instance 2 in `firmware/port/usb.c` / `usb.h`: the four
      `hand_uart_host_t` callbacks for `HAND_USB_CDC_SERIAL`, a
      `tud_cdc_line_coding_cb` branch that calls `hand_board_serial_coding()` for
      that instance only (leaving the existing DUT branch as it is),
      `work |= hand_board_serial_pump(&serial_host);` beside
      `work |= hand_uart_bridge_pump();` inside `hand_ctl_poll()`, and
      `hand_board_serial_boot()` called from
      `hand_usb_init()` — which `main.c` already calls before the io task starts,
      so no file outside the change's boundary is edited.
      Verify: `cmake --build build/pico2 -j && cmake --build build/hand_rp2354b -j` succeed; `grep -n "HAND_USB_CDC_SERIAL" firmware/port/usb.c` shows the four callback bodies and the line-coding branch using the instance macro; `awk '/^bool hand_ctl_poll/,/^}/' firmware/port/usb.c | grep -n "work |= hand_board_serial_pump"` prints a match; `awk '/^void hand_usb_init/,/^}/' firmware/port/usb.c | grep -n "hand_board_serial_boot"` prints a match; `git status --porcelain -- firmware/src` prints nothing.
- [x] 2.4 Declare `serial:0` in `firmware/boards/pico2/board_ctrl.c` between
      the unchanged `repl:0` and `swd:0` entries — transport `uart`, endpoint
      `usb` on the `board` device at `HAND_USB_ITF_SERIAL`, `.peripheral` UART1,
      `.uart_index 1`, `.tx_pin 4`, `.rx_pin 5`, `.uart_aux 0` — with a
      `_Static_assert` that the entry's interface collides with no other function
      and that the two static channels use different instances; add `4` and `5`
      to `hand_reserved_pins` and move its count assertion from six to eight.
      Verify: `cmake --build build/pico2 -j` succeeds, `grep -n "serial:0\|HAND_USB_ITF_SERIAL\|uart_index\|tx_pin\|rx_pin\|reserved" firmware/boards/pico2/board_ctrl.c` shows the entry naming the descriptor constant with instance 1 and pins 4/5 and the eight reserved pins, and `git diff --stat -- firmware/boards/hand_rp2354b` is empty.
- [x] 2.5 Confirm the carrier capacity follows from the table with no change to
      `firmware/port/chan_carrier.c`: the static entry's `.peripheral` and
      `.uart_index` mark instance 1 used, so both `pico2` instances are taken
      and a package board UART carrier is refused with the existing reason
      (`chan_carrier.c` checks pins first, so a refusal naming a pin is not this
      refusal).
      Verify: `git diff --stat -- firmware/port/chan_carrier.c` prints nothing (or the diff is justified in the report), `grep -n "no uart instance is free" firmware/port/chan_carrier.c` shows the existing reason text, and the refusal itself is observed on the board in 5.4.

## 3. Focused host-runnable check

- [x] 3.1 Add `firmware/port/board_serial_bridge_check.c` and a
      `hand-board-serial-check` target in `firmware/cmake/test.cmake` behind
      `hand-test`, compiling ONLY `board_serial_bridge.c`, `swd_uart_bridge.c`,
      `stream_buf.c` and the checker — no `ctl_proto.c`, no
      `ctl_proto_vector_stubs.c`, no QCBor, no `board_ctrl.c`. The checker
      defines its own fixture `hand_channels` / `hand_channel_count` (one
      `serial:0` entry: `usb` on the `board` device at `HAND_USB_ITF_SERIAL`,
      `.peripheral` non-NULL, `uart_index 1`, `tx_pin 4`, `rx_pin 5`), its own
      fakes for `hand_uart_hw_*` and `hand_mode_is_uart()`, and its own
      `hand_uart_host_t` recording what the module writes to the host. The fakes
      record the port index and pins of every hardware call, the coding of the
      last enable/apply, the bytes handed to `hand_uart_hw_tx_put`, a scripted
      RX source for `hand_uart_hw_rx_read` and a call count for
      `hand_mode_is_uart()`. It asserts: boot enables instance 1 on pins 4/5 with
      115200 8N1 and attaches it, and never disables or detaches it; an accepted
      coding (`9600`, 7 data bits, `stop_bits 2`, even parity) is applied to that
      port and `hand_uart_coding()` — the DUT store — is untouched; a rejected
      coding (bit rate 0, `stop_bits 1` for 1.5 stop bits, `parity 3` for mark,
      four data bits) leaves the module's coding in effect and adds no apply;
      host bytes reach the recorded TX bytes in order and scripted RX bytes reach
      the host in order while the port is open, while RX bytes arriving with the
      host port closed are dropped; `hand_board_serial_pump` returns `true`
      when it moves RX or TX bytes and `false` on an idle round with nothing to
      move; every recorded hardware call used instance 1
      and pins 4/5; `hand_mode_is_uart()` is never called. It exits non-zero
      naming the failed assertion. The same source builds and runs for both
      boards.
      Verify: `cmake --build build/pico2 --target hand-test && cmake --build build/hand_rp2354b --target hand-test` both succeed and print the assertion names, `build/pico2/hand-board-serial-check && build/hand_rp2354b/hand-board-serial-check` exit 0, and `git diff --stat -- firmware/port/ctl_proto_vector_stubs.c firmware/port/ctl_proto_vector_check.c firmware/port/ctl_proto_stream_vector_check.c` prints nothing.

## 4. Documentation

- [x] 4.1 Update `doc/hardware.md`: state `pico2`'s eight-interface composite
      and its `serial:0` channel (board interface 6, UART1, TX GPIO4, RX GPIO5,
      independent of the `swd`/`uart` function) beside the unchanged
      `hand_rp2354b` baseline, and record that `pico2` now refuses package board
      UART carriers because both instances are static.
      Verify: `grep -n "serial:0\|GPIO4\|GPIO5\|interface 6\|eight" doc/hardware.md` shows the `pico2` statements, and `grep -n "hand_rp2354b" doc/hardware.md | head -20` shows its six-interface baseline unchanged.
- [x] 4.2 Check the READMEs for `pico2` USB facts this change makes false and
      fix only what is false or now collides with `serial:0`: fix the pre-existing
      stale interface number in BOTH `README.md` and `README.zh-CN.md`'s `swd:0`
      FAQ (`USB interface 6` → `USB interface 4` and `USB 接口 6` → `USB 接口 4`,
      since `swd:0` is on interface 4 and interface 6 is now `serial:0` on
      `pico2`).
      Verify: `grep -n "pico2\|interface\|CDC\|接口" README.md README.zh-CN.md` — record in the report the `swd:0` interface prose lines in both files; `grep -n "5th serial channel (USB interface 4)" README.md` and `grep -n "第 5 路串口（USB 接口 4）" README.zh-CN.md` both print a match, and `grep -n "5th serial channel (USB interface 6)" README.md` and `grep -n "USB 接口 6" README.zh-CN.md` both exit 1.

## 5. Board verification on the connected `pico2` (`hw_id C251374322ADE6BC`)

Every temporary artifact this group creates — test documents, query scripts,
dumps, captured output — SHALL be written under `/tmp/...`, never inside the
repository worktree: a stray untracked file fails Gate 3.

- [x] 5.1 Flash the built image and confirm enumeration.
      Verify: `picotool load -f -x build/pico2/hand-fw-pico2.uf2`, then `lsusb -v -d 2e8a:0009 | grep -E "bNumInterfaces|bInterfaceNumber|iInterface"` (run with `sudo` if the host hides string descriptors) shows eight interfaces numbered 0..7 with no gap and interface 6 named `serial:0`, `ls /dev/ttyACM*` shows three ports for the board, and `./target/debug/hand device list` (after `cargo build -p hand`) still reports `hw_id` `C251374322ADE6BC`.
- [x] 5.2 Confirm the description and the binding. Write a small
      standard-library COBS/CBOR query script under `/tmp/...` (run with
      `uv run`) that opens the board's control port with DTR asserted, sends one
      `board.describe` request and prints the decoded result; record its output.
      Verify: that script's `board.describe` answer carries `channels` in the order `repl:0`, `serial:0`, `swd:0`, with `serial:0`'s endpoint `type` `usb`, `device` `board`, `interface` `6` and `swd:0`'s `interface` `4`, and an empty `refused`; `./target/debug/hand channel ls --json` prints rows for `repl:0`, `serial:0`, `swd:0` in that order, each with `state` `capturing` (the rows carry `dut`, `channel`, `alias`, `transport`, `state` and the two rates — no interface numbers, which is why the interfaces come from `board.describe`); `./target/debug/hand channel send serial:0 "AT"` reports the bytes sent without error.
- [x] 5.3 Confirm independence from the debug-line function, through `repl:0`.
      Verify: `./target/debug/hand channel send repl:0 "import hand; hand.debug.select('uart')"` (text payload; `send` appends the configured line ending, default LF, which executes the line — check `./target/debug/hand channel send --help`, and use `--raw <HEX>` with an explicit `0d`/`0a` if the REPL needs it), then `./target/debug/hand channel read repl:0`; `./target/debug/hand channel send repl:0 "hand.debug.state()"` followed by `hand channel read repl:0` shows `uart`; `./target/debug/hand channel ls --json` still shows `serial:0` `capturing` and `./target/debug/hand channel send serial:0 "AT"` succeeds; repeat with `'swd'` and confirm `state()` reports `swd` and `serial:0` still captures and sends. Leave the function in `swd`. If a step cannot be driven on this bench, record `Not verified (<reason>)`.
- [x] 5.4 Observe the carrier refusal on `pico2`, protecting the bench's
      package. Back up first: `./target/debug/hand device dump --to /tmp/<dir> --device C251374322ADE6BC --force`. Write a minimal valid product plugin document under `/tmp/...` (validate it offline with `./target/debug/hand plugin check --json`) whose channel section declares one `board`-device carrier with `channel` `serial:4` (a locator the board does not declare), `peripheral` `uart`, `tx` `8` and `rx` `9` — pins that exist on `pico2` and that the board reserves for nothing (reserved: 16, 17, 23, 24, 25, 29, and 4/5 after this change) — because `chan_carrier.c` checks pins before it looks for a free instance, so reserved pins would produce a pin refusal instead of the instance refusal.
      Verify: `./target/debug/hand device setup --from /tmp/<dir>/plugin.json --device C251374322ADE6BC`, reset the board, and run the 5.2 query script: `refused` names `serial:4` with the no-free-instance reason and `channels` still declares exactly `repl:0`, `serial:0`, `swd:0`; then restore — re-publish the backup with `hand device setup --from <backup dir>/plugin.json --device C251374322ADE6BC` (or record that the board published none) and reset again, confirming `board.describe` no longer carries the synthetic carrier. If it cannot be driven on this bench, record `Not verified (<reason>)`.
- [x] 5.5 End-to-end byte loopback across GPIO4 and GPIO5.
      Verify: with an external jumper from GPIO4 to GPIO5 fitted, `./target/debug/hand channel send serial:0 "loop"` then `./target/debug/hand channel read serial:0` returns `loop`; without such wiring this task is reported as `Not verified (no external GPIO4-GPIO5 loopback wiring)` and no loopback is claimed.
- [x] 5.6 Leave the board running the final built `pico2` firmware with its
      original package restored.
      Verify: `lsusb -v -d 2e8a:0009 | grep -c bInterfaceNumber` prints `8` and `./target/debug/hand channel ls` lists the three channels.

## 6. Repo checks

- [x] 6.1 Format the touched C and header files with the repository's
      `.clang-format`, then check them: run `clang-format -i` on each file
      first (the untouched `firmware/boards/pico2/board_ctrl.c` already fails a
      dry run on pre-existing lines), then re-run the dry run.
      Verify: `clang-format -i firmware/port/hand_usb_itf.h firmware/port/usb_desc.h firmware/port/usb.c firmware/port/usb.h firmware/port/tusb_config.h firmware/port/swd_uart_bridge.c firmware/port/swd_uart_bridge.h firmware/port/board_serial_bridge.c firmware/port/board_serial_bridge.h firmware/port/board_serial_bridge_check.c firmware/boards/pico2/board_config.h firmware/boards/pico2/board_ctrl.c && clang-format --dry-run --Werror firmware/port/hand_usb_itf.h firmware/port/usb_desc.h firmware/port/usb.c firmware/port/usb.h firmware/port/tusb_config.h firmware/port/swd_uart_bridge.c firmware/port/swd_uart_bridge.h firmware/port/board_serial_bridge.c firmware/port/board_serial_bridge.h firmware/port/board_serial_bridge_check.c firmware/boards/pico2/board_config.h firmware/boards/pico2/board_ctrl.c` exits 0 (record `tool missing` if `clang-format` is absent); if `-i` changed any line outside this change's edits, record which.
- [x] 6.2 Confirm no host Rust file changed, so the Rust gates are not run.
      Verify: `git status --porcelain -- host` prints nothing; record in the report that `cargo fmt --check`, `cargo clippy`, `cargo test` and `cargo doc` were not run because no host code changed.
