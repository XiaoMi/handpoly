# Design

## Context

The device is a USB composite device built on TinyUSB (`port/usb.c`): two CDC
functions (`REPL`, `control`), the Pi vendor reset interface, and the
CMSIS-DAP v2 vendor interface (number 5, class 0xFF, WinUSB via MS OS 2.0).
VID/PID live once in the device descriptor (`USBD_VID`/`USBD_PID`,
`port/usb.c:86-87`) and are shared by every interface; interfaces carry only
class codes and string names. The three identity surfaces — USB descriptors,
`DAP_Info` in `port/usb_dap.c`, and `MICROPY_PY_SYS_PLATFORM` in
`port/mpconfigport.h` — currently duplicate the literals `hand`/`hand-fw`
with parity enforced only by comments and `tools/test_dap.py` assertions. See
proposal.md for motivation.

## Goals / Non-Goals

**Goals:**

- Branded identity (`Xiaomi` / `HAND`) on all three surfaces in one change,
  with the MicroPython REPL gaining a branded machine name.
- Make cross-surface identity consistency structural (single definition),
  because `specs/device-identity` now requires it.
- Keep every discovery/driver mechanism working: picotool flashing, udev
  behavior, OpenOCD/pyOCD binding, MS OS 2.0 WinUSB registry.

**Non-Goals:**

- Changing VID/PID, the descriptor layout, interface numbers, interface
  strings, endpoints, or the serial number source (board unique ID).
- Introducing a board/variant layer for future hardware revisions.
- Renaming the firmware project identifiers (`hand-fw` CMake target,
  directories, internal comments) — those are engineering names, not device
  identity.

## Decisions

### D1: VID/PID stays `0x2E8A/0x0009`
Moving to Xiaomi's VID `0x2717` was considered and rejected: picotool only
searches VID `0x2E8A`, so `tools/flash.sh -f` (forced reset-to-BOOTSEL over
USB, the purpose of the vendor reset interface, `CMakeLists.txt:193`) would
die; udev whitelists and OpenOCD's `cmsis_dap_vid_pid` would need re-setup on
every machine; and an unallocated PID under Xiaomi's VID risks colliding with
existing Xiaomi phone INF bindings on Windows. String branding does not
require bus-level ownership. (Recovery path if this is ever revisited: a
REPL-triggered BOOTSEL reboot would make flashing VID-independent — out of
scope here.)

### D2: Product string is plain `HAND`
Alternatives: `HAND Debugger` (self-describing but redundant next to the
`CMSIS-DAP` interface string) and `Xiaomi HAND` (redundant with the
manufacturer string). Plain `HAND` reads as "Xiaomi HAND" in Device Manager
and keeps the `/dev/serial/by-id` prefix short (`usb-Xiaomi_HAND_*`).

### D3: `sys.platform` becomes `hand`
Lowercase, platform-style, matching upstream MicroPython conventions
(`rp2`, `esp32`) — it names the platform the VM runs on, not the firmware
build. Alternative (keep `hand-fw`) would leave the MicroPython surface
unbranded, against the user's stated intent. This is a user-visible value
change; REPL scripts branching on it must be updated (documented in
proposal Impact).

### D4: Board/MCU names defined in `port/mpconfigport.h`, next to `MICROPY_PY_SYS_PLATFORM`
Define `MICROPY_HW_BOARD_NAME "Xiaomi HAND"` and `MICROPY_HW_MCU_NAME
"RP2350"` in the same identity block as `MICROPY_PY_SYS_PLATFORM`. The header
is included by `py/mpconfig.h` before `MICROPY_BANNER_MACHINE` is computed, so
the banner falls through to `MICROPY_HW_BOARD_NAME " with " MICROPY_HW_MCU_NAME`
and `sys.implementation._machine` follows automatically — no pyexec or core
changes. Alternative (compile definitions in `cmake/micropython.cmake`)
rejected: it would split the identity strings across build and port layers for
a port that has exactly one board; the header already hosts
`MICROPY_PY_SYS_PLATFORM` as precedent. Verification that the macro reaches
the banner is part of the on-hardware task, not a separate spike.

### D5: Identity strings get a single source: `port/usb.h`
`port/usb.h` SHALL define `HAND_USB_MANUFACTURER "Xiaomi"` and
`HAND_USB_PRODUCT "HAND"`; `port/usb.c` (descriptor `desc_str` table) and
`port/usb_dap.c` (`hand_dap_get_vendor_string`/`hand_dap_get_product_string`)
consume those defines. Today the two files duplicate literals with only a
parity comment; the new spec requirement (identity consistency) makes
comment-level parity insufficient, and one definition removes the drift class
entirely. Alternative (keep duplicated literals + host-side assertions only)
rejected: tests catch drift after the fact, the define prevents it.
MicroPython strings (`D3`/`D4`) are not shared with the USB ones — they are
different surfaces with different casing conventions (`hand` vs `HAND`,
"Xiaomi HAND" spelled out), so a shared constant would be forced.

## Risks / Trade-offs

- [Stale `/dev/serial/by-id` references on dev machines and in user scripts]
  → new prefix `usb-Xiaomi_HAND_<serial>-ifNN` documented in proposal Impact;
  `tools/test_lifecycle.py` usage line updated in the same PR.
- [`lsusb`/`udevadm` still show bus vendor "Raspberry Pi" while strings say
  Xiaomi] → accepted, explicit consequence of D1; pinned by the spec so a
  future VID move is a deliberate, spec-amending act.
- [`sys.platform` value change breaks REPL scripts] → recorded as breaking in
  proposal; firmware-side consumers: none found (`tools/*.py` checked).
- [Windows MS OS 2.0 descriptor cache] → no risk: descriptor content,
  VID/PID, and serial are all unchanged, so cached registry entries stay
  valid.
- [qstr/build fallout from `mpconfigport.h` edits] → the added macros are
  plain C strings (banner only), not qstr-bearing; a clean rebuild is included
  in the tasks.

## Migration Plan

Flash new firmware with `tools/flash.sh` (unaffected: VID unchanged). Host tool updates land in the same change so a synced checkout is
self-consistent: `test_dap.py`, `test_lifecycle.py`, `test_target.py`, the
`DAP_Info` product sentinels in the real-target tool `test_swd_lifecycle.py`,
and the mock identity strings in the C harnesses (`test_fuzz.c`,
`test_dap_query.c`, `test_dap_query512.c`, `test_dap_capture.c`) and Python
unit mocks (`test_swd_lifecycle_unit.py`) under `tools/`. External scripts
must re-point by-id paths. Rollback is a plain revert — strings only, no
persisted state or format migration.

## Open Questions

None.
