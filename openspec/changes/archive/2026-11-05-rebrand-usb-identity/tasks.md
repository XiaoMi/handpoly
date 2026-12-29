# Tasks

## 1. Shared identity definitions

- [x] 1.1 Add `HAND_USB_MANUFACTURER "Xiaomi"` and `HAND_USB_PRODUCT "HAND"` to `port/usb.h` (design D5); verify with `grep -n 'HAND_USB_MANUFACTURER\|HAND_USB_PRODUCT' port/usb.h` (compile proof lands in 2.3)
- [x] 1.2 Point `port/usb.c` `desc_str` table entries `[STR_MANUF]` and `[STR_PRODUCT]` at the new defines; verify with `grep -n 'HAND_USB_MANUFACTURER\|HAND_USB_PRODUCT\|USBD_VID\|USBD_PID' port/usb.c` (defines used, VID/PID macros untouched)

## 2. Firmware identity surfaces

- [x] 2.1 Update `port/usb_dap.c` `hand_dap_get_vendor_string()`/`hand_dap_get_product_string()` to use the shared defines and refresh the "Same USB identity" comment; verify with `grep -n '"hand"\|"hand-fw"' port/usb.c port/usb_dap.c` returning nothing (identity files only — engineering names elsewhere stay, per design Non-Goals)
- [x] 2.2 Update `port/mpconfigport.h`: set `MICROPY_PY_SYS_PLATFORM "hand"` and add `MICROPY_HW_BOARD_NAME "Xiaomi HAND"` + `MICROPY_HW_MCU_NAME "RP2350"` next to it (design D3/D4); verify with `grep -n 'MICROPY_PY_SYS_PLATFORM\|MICROPY_HW_BOARD_NAME\|MICROPY_HW_MCU_NAME' port/mpconfigport.h` (compile proof lands in 2.3)
- [x] 2.3 Clean build: `cmake -B build && cmake --build build -j` (per AGENTS.md); verify zero new warnings and `hand-fw` target builds

## 3. Host-side tools and tests

- [x] 3.1 Update every `b"hand"`/`b"hand-fw"` identity literal in `tools/test_dap.py` to `b"Xiaomi"`/`b"HAND"` (coverage is grep-driven, not line-enumerated; do not touch docstrings/project-name messages); keep `VID`/`PID` constants at `0x2E8A`/`0x0009`; verify by `python3 -m py_compile tools/test_dap.py` and `grep -n 'b"hand"\|b"hand-fw"' tools/test_dap.py` returning nothing
- [x] 3.2 Add the spec's host-side identity assertions: in `tools/test_dap.py`, USB string descriptors (manufacturer `Xiaomi`, product `HAND`, serial equals `DAP_Info` 0x03); in `tools/test_lifecycle.py`, REPL-side checks (`sys.platform` == `hand`, `sys.implementation._machine` contains `Xiaomi HAND with RP2350`); verify by `python3 -m py_compile tools/test_dap.py tools/test_lifecycle.py` (runtime proof runs in group 4, which needs a board)
- [x] 3.3 Update `tools/test_lifecycle.py` usage line to `/dev/serial/by-id/usb-Xiaomi_HAND_<serial>-if00` and `tools/test_target.py` probe message to the new product string; verify `python3 -m py_compile` on both
- [x] 3.4 Rebrand the remaining host-side brand consumers found in review (blocker B1 + nits N1–N3): swap the two `b"hand-fw"` `DAP_Info` sentinels in `tools/test_swd_lifecycle.py` (~line 152-156 and ~243) to `b"HAND"`; swap the mock DAP identity in the C harnesses `tools/test_fuzz.c`, `tools/test_dap_query.c`, `tools/test_dap_query512.c`, `tools/test_dap_capture.c` (vendor `hand`→`Xiaomi`, product `hand-fw`→`HAND`); change the default `info_payload` in `tools/test_swd_lifecycle_unit.py` (~line 51) to `b"HAND"`; change the stale `hand-fw device (2e8a:0009)` wording to the new product string in `tools/test_swd.py` (~line 84) and `tools/test_swd_lifecycle.py` (~line 346) to the new product string; verify with `python3 -m py_compile tools/test_swd_lifecycle.py tools/test_swd_lifecycle_unit.py tools/test_swd.py`, `grep -n '"hand"\|"hand-fw"' tools/test_fuzz.c tools/test_dap_query.c tools/test_dap_query512.c tools/test_dap_capture.c` returning nothing, and `bash tools/test_port.sh` exiting 0

## 4. On-hardware verification (requires board; deferred while the board is unavailable — must pass before archive)

- [ ] 4.1 Flash with `tools/flash.sh` and confirm the forced-reboot path still works (VID unchanged, picotool finds the running app); verify flash completes without touching BOOTSEL
- [ ] 4.2 USB identity: `lsusb -d 2e8a:0009 -v` (or pyusb) shows manufacturer `Xiaomi`, product `HAND`; `/dev/serial/by-id` contains `usb-Xiaomi_HAND_*-if00/-if02` (CDC interfaces only — the WinUSB DAP interface binds no tty); then run `python3 tools/test_dap.py --serial <serial>` end to end (serial read off the by-id path; includes 3.2's new assertions)
- [ ] 4.3 MicroPython identity: open the REPL and check the banner contains `Xiaomi HAND with RP2350`, then run `python3 tools/test_lifecycle.py --repl <REPL by-id path>` (includes 3.2's `sys.platform`/`_machine` assertions)
- [ ] 4.4 DAP tool smoke: OpenOCD or pyOCD discovers the probe and displays the new identity (connect + `targets`/`probe list`), confirming interface-level discovery is unaffected
- [ ] 4.5 SWD regression: run `python3 tools/test_swd_lifecycle.py --serial <serial>` end to end (exercises 3.4's rebranded `DAP_Info` sentinels on hardware)

## Workflow follow-up

- Run `openspec validate rebrand-usb-identity --strict` and resolve any findings.
- Archive only after every task in group 4 passes on hardware (board currently unavailable — group 4 and archive are deferred until it returns).
- Archive the change after review; the archived delta becomes `openspec/specs/device-identity/spec.md`.
