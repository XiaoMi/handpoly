# Proposal: Rebrand the USB device identity to Xiaomi HAND

## Why

The device currently presents itself to the world as `hand` / `hand-fw` — the
firmware project's working names, not a product identity. As the device is
presented as a Xiaomi product, its three user-visible identity surfaces (USB
descriptors, the CMSIS-DAP protocol identity, and the MicroPython platform
strings) should carry the product brand. Today they agree with each other but
only because each file duplicates the working names; no spec pins them, and
`openspec/specs/` is empty, so the device identity capability has no source of
truth at all.

## What Changes

- USB device descriptor strings (`port/usb.c`): manufacturer `hand` → `Xiaomi`,
  product `hand-fw` → `HAND`.
- CMSIS-DAP protocol identity (`port/usb_dap.c`): `DAP_Info` vendor (ID 0x01)
  `hand` → `Xiaomi`, product (ID 0x02) `hand-fw` → `HAND`, keeping the parity
  with the USB strings that the file already documents.
- MicroPython platform identity (`port/mpconfigport.h`):
  `MICROPY_PY_SYS_PLATFORM` `hand-fw` → `hand` (lowercase platform-style, in
  line with upstream `rp2`/`esp32` conventions), plus new
  `MICROPY_HW_BOARD_NAME "Xiaomi HAND"` and `MICROPY_HW_MCU_NAME "RP2350"`
  definitions so the REPL banner and `sys.implementation._machine` report the
  branded board instead of falling back to the platform string.
- Host-side test fixtures (`tools/test_dap.py`, `tools/test_lifecycle.py`,
  `tools/test_target.py`) updated for the new strings and the new
  `/dev/serial/by-id` path prefix (`usb-Xiaomi_HAND_<serial>-ifNN`).
- **NOT changed**: USB VID/PID stays `0x2E8A/0x0009` (Raspberry Pi). VID/PID is
  device-level identity shared by every interface; moving off the Pi VID would
  break `picotool load -f` (tools/flash.sh), require per-machine udev rules and
  explicit OpenOCD `cmsis_dap_vid_pid` configuration, and risks PID collision
  with existing Xiaomi phone drivers on Windows. String rebranding does not
  need it. Interface strings (`REPL`, `control`, `Reset`, `CMSIS-DAP`), the
  MS OS 2.0 descriptors, and the serial number (board unique ID) are unchanged.

## Capabilities

### New Capabilities

- `device-identity`: the stable identity the device presents to hosts and
  tools — USB descriptor strings (VID/PID, manufacturer, product, serial),
  the CMSIS-DAP `DAP_Info` identity, and the MicroPython platform/board
  strings — and the requirement that all surfaces report a consistent
  product identity.

### Modified Capabilities

None. (`openspec/specs/` is empty; this change establishes the first one.)

## Impact

- Firmware: `port/usb.c` (descriptor string table), `port/usb_dap.c`
  (`DAP_Info` strings), `port/mpconfigport.h` (platform/board macros). No
  protocol, endpoint, descriptor-layout, or scheduling changes; the REPL and
  control links are untouched.
- Host tools: `tools/test_dap.py` (VID/PID constants stay; identity literals updated
  throughout; new USB string-descriptor assertions), `tools/test_lifecycle.py`
  (by-id example in the usage line; new REPL-side identity assertions),
  `tools/test_target.py` (probe-detection message), `tools/test_swd_lifecycle.py`
  (`DAP_Info` product sentinels follow the new string), and the mock identity
  data/messages in `tools/test_fuzz.c`, `tools/test_dap_query.c`,
  `tools/test_dap_query512.c`, `tools/test_dap_capture.c`,
  `tools/test_swd_lifecycle_unit.py`, `tools/test_swd.py`.
- User-visible / compatibility (breaking for stale references only):
  - Device Manager / `lsusb` strings become `Xiaomi HAND`; bus identity
    (`lsusb` vendor name) stays "Raspberry Pi" by the VID decision above.
  - `/dev/serial/by-id` entries become
    `usb-Xiaomi_HAND_<serial>-if00/-if02` (only the CDC interfaces bind a tty;
    the WinUSB DAP interface binds none); scripts matching the old
    `usb-hand_hand-fw_*` prefix break.
  - `sys.platform` changes value (`hand-fw` → `hand`); REPL scripts branching
    on it break. The REPL banner gains the `Xiaomi HAND with RP2350` machine
    name; `sys.implementation._machine` changes accordingly.
  - pyOCD/OpenOCD DAP discovery is unaffected (interface number 5, class 0xFF,
    interface string `CMSIS-DAP`, MS OS 2.0 registry are unchanged).
