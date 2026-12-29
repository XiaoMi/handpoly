# Proposal

## Why

The product's official display name is now `HANDPoly`, with `HAND` formally retained as its accepted abbreviation and `hand` as the CLI command. README titles and board-facing identity strings still present the retired `Xiaomi` / `HAND` / `Xiaomi HAND` product branding and must be aligned with the new display name without disturbing the established `hand` software interfaces.

## What Changes

- Update only the header block inside `<div align="center">...</div>` in `README.md` and `README.zh-CN.md`: change `# HAND` to `# HANDPoly`, add the exact bolded abbreviation statement naming `HAND` and CLI command `` `hand` `` as the last Markdown line before `</div>`, and leave the tagline, navigation, language links, badges, and all body content below the header unchanged.
- **BREAKING** for consumers matching the retired USB string values: change USB manufacturer and product strings to `HANDPoly` (`HAND_USB_MANUFACTURER` and `HAND_USB_PRODUCT` in `firmware/port/usb.h`) while keeping VID `0x2E8A`, PID `0x0009`, macro names, string indices, serial behavior, and interface naming unchanged.
- **BREAKING** for consumers matching retired `DAP_Info` strings: CMSIS-DAP `DAP_Info` vendor (`0x01`) and product (`0x02`) automatically become `HANDPoly` through the shared USB macros; serial (`0x03`) remains the board unique ID.
- **BREAKING** for consumers matching the retired MicroPython board label: change `MICROPY_HW_BOARD_NAME` in `firmware/port/mpconfigport.h` from `"Xiaomi HAND"` to `"HANDPoly"` so the REPL banner and `sys.implementation._machine` carry `HANDPoly with RP2350`; `sys.platform` stays `"hand"` and `MICROPY_HW_MCU_NAME` stays `"RP2350"`.
- Change only the `pico_set_program_description` literal in `firmware/CMakeLists.txt` to `"HANDPoly firmware for ${PICO_BOARD}"`; keep `project(hand-fw ...)`, target `hand-fw`, output/program name `hand-fw-${PICO_BOARD}`, and all `HAND_FW_*` / `HAND_DAP_*` variables unchanged.
- Update only the identity assertions and mock identity fields in daemon tests to match the new values; leave non-identity strings and `HAND PC SDK` negative-absence assertions unchanged.

The abbreviation convention intentionally leaves `HAND` in README headings/navigation/prose below the header, `NOTICE` (including line 1), `AGENTS.md`, `skill.md` / `HAND PC SDK`, legal copyright headers (`Copyright (C) 2026 Xiaomi Corporation`), and `LICENSE` untouched. `device-identity` main specs are not edited directly; changes sync only if archive/sync is later authorized.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `device-identity`: USB manufacturer/product, CMSIS-DAP `DAP_Info` vendor/product, MicroPython machine/banner board name, and cross-surface vendor/product values change from `Xiaomi` / `HAND` / `Xiaomi HAND` to `HANDPoly`; VID/PID, serial, and `sys.platform = hand` requirements are unchanged. `Composite interface naming and numbering` is unchanged.

## Impact

- Documentation: `README.md`, `README.zh-CN.md` (header block only).
- Firmware: `firmware/port/usb.h`, `firmware/port/mpconfigport.h`, `firmware/CMakeLists.txt` (string literals and macro values only; no comments added or changed, no identifier or target renames). `firmware/port/usb_dap.c` and `firmware/port/usb.c` pick up the macro values with no source edit.
- Host tests: `host/crates/daemon/src/control/tests.rs`, `host/crates/daemon/src/discovery/tests.rs`, and optionally matching mock USB `product` fixture strings in `host/crates/daemon/src/channel/manager/tests/binding.rs`, `host/crates/daemon/src/channel/manager/tests/harness.rs`, and `host/crates/daemon/tests/serve_channel.rs`. Host discovery selects boards by VID/PID/interface, not manufacturer/product strings.
- Unchanged surfaces: CLI/binary name `hand` and `--version` format, crate names/paths, `import hand` and `modhand.c`, `sys.platform = "hand"`, `.hand` config/state/pipe names, board model `hand_rp2354b`, `hand-fw` target and artifact filenames, `HPKG` and wire protocols/fixtures (`scripts/**` untouched), `HAND_*`/`hand_*` identifiers and env vars, `Cargo.lock`, `openspec/specs/**`, `openspec/changes/archive/**`, `firmware/lib/**`, CI workflow files, and git remotes.
- Verification boundaries: host checks, firmware cross-builds for `hand_rp2354b` and `pico2`, and offline `picotool info -a` inspection run on this Linux host without hardware. Native Windows execution and physical-board USB enumeration, `DAP_Info`, and REPL checks are post-change manual checks and remain `Not verified` here.
