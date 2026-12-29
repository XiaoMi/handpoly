# Design

## Context

See `proposal.md` for motivation. Today USB manufacturer/product strings share the macros `HAND_USB_MANUFACTURER` (`"Xiaomi"`) and `HAND_USB_PRODUCT` (`"HAND"`) in `firmware/port/usb.h`; `firmware/port/usb.c` places both macros in the TinyUSB string descriptor table, and `firmware/port/usb_dap.c` already serves `DAP_Info` vendor (`0x01`) and product (`0x02`) from those same macros. MicroPython derives the REPL banner and `sys.implementation._machine` from `MICROPY_HW_BOARD_NAME` (`"Xiaomi HAND"`) and `MICROPY_HW_MCU_NAME` (`"RP2350"`), while `MICROPY_PY_SYS_PLATFORM` (`"hand"`) independently sets `sys.platform`. Firmware CMake sets `pico_set_program_description` separately from `project(hand-fw ...)` and `OUTPUT_NAME` / `pico_set_program_name` (`hand-fw-${PICO_BOARD}`). Host discovery matches `HAND_VID` (`0x2e8a`), `HAND_PID` (`0x0009`), and the control interface number rather than manufacturer/product strings. Main spec `device-identity` pins `Xiaomi` / `HAND` / `Xiaomi HAND with RP2350` and is updated only through archive/sync, not edited in place during implementation.

## Goals / Non-Goals

**Goals:**

- Present `HANDPoly` as the display title on both README headers and as the USB manufacturer/product, CMSIS-DAP vendor/product, MicroPython board name, and UF2 program description.
- Explicitly declare `HAND` as the abbreviation for `HANDPoly` and `hand` as the CLI command in both README headers while leaving `HAND` prose, headings, and anchors elsewhere intact.
- Keep macro names, identifiers, target/artifact names, serial number generation, `sys.platform`, and interface layout bit-for-bit unchanged.
- Verify README structure, firmware cross-builds, UF2 metadata, and host tests non-interactively on Linux without a board or Windows.

**Non-Goals:**

- Renaming CLI `hand`, crates, Cargo metadata descriptions, C symbols/macros, `import hand`, `.hand` paths/pipes, board model `hand_rp2354b`, `hand-fw` target or artifact filenames, or CI workflow files.
- Editing `NOTICE`, `LICENSE`, legal copyright headers, `AGENTS.md`, `skill.md` / `HAND PC SDK` strings, or README body content below the `<div align="center">` header block.
- Touching `scripts/**`, wire fixtures, `openspec/specs/**`, `openspec/changes/archive/**`, `firmware/lib/**`, or `Cargo.lock`; adding C source comments; committing or archiving.

## Decisions

1. **Apply README 写法 A strictly inside the header `<div>`.** Change `# HAND` to `# HANDPoly` and insert the exact bolded statement as the final Markdown line after the badges, separated from `</div>` by a blank line:
   - `README.md`: ``**HANDPoly (Hardware Automation aNd Debugger) is abbreviated as HAND below and in the code repositories (CLI command: `hand`).**``
   - `README.zh-CN.md`: ``**HANDPoly（Hardware Automation aNd Debugger）在下文与代码仓库中简称为 HAND（命令行工具为 `hand`）。**``
   Leave the tagline, `Why HAND` / `为什么需要 HAND` nav labels and `#why-hand` / `#为什么需要-hand` anchors, language links, and badges byte-identical, and leave everything from `</div>` onward byte-identical. Alternative of rewriting downstream `HAND` headings/prose was rejected by the human in favor of the declared abbreviation convention.

2. **Change values at the existing single-source macros, not at consumers.** In `firmware/port/usb.h`, set `HAND_USB_MANUFACTURER` to `"HANDPoly"` and `HAND_USB_PRODUCT` to `"HANDPoly"`. Because both `usb.c` (USB string descriptors) and `usb_dap.c` (`DAP_Info` `0x01`/`0x02`) read these macros, USB and CMSIS-DAP identities change together with zero edits to `usb.c` or `usb_dap.c` and no chance of cross-surface drift. Macro names and `HAND_USB_STR_*` indices stay unchanged. Alternative of editing `usb_dap.c` separately is unnecessary and violates least-change.

3. **Change only `MICROPY_HW_BOARD_NAME` for MicroPython board identity.** Set it to `"HANDPoly"` in `firmware/port/mpconfigport.h` and leave `MICROPY_HW_MCU_NAME` (`"RP2350"`) and `MICROPY_PY_SYS_PLATFORM` (`"hand"`) untouched, producing `HANDPoly with RP2350` in banner and `_machine` while preserving `sys.platform == "hand"`. Change no comments.

4. **Change only the CMake program description literal.** Set `pico_set_program_description(hand-fw "HANDPoly firmware for ${PICO_BOARD}")` in `firmware/CMakeLists.txt`. Keep `project(hand-fw ...)`, `OUTPUT_NAME "hand-fw-${PICO_BOARD}"`, `pico_set_program_name(...)`, and all `HAND_FW_*` / `HAND_DAP_*` variables untouched. Offline `picotool info -a` on the built UF2 verifies both the new description and unchanged program name `hand-fw-<board>` without a connected board. `mcu-target` does not pin program description text, so it gets no delta.

5. **Update identity assertions/mocks narrowly in daemon tests.** Replace the two `"Xiaomi HAND with RP2350"` banner expectations in `host/crates/daemon/src/control/tests.rs` with `"HANDPoly with RP2350"` (keeping version/date text), and update `host/crates/daemon/src/discovery/tests.rs` mock `manufacturer`/`product` to `"HANDPoly"`/`"HANDPoly"`. Also update the optional mock USB `product: Some("HAND".to_owned())` fixture values to `"HANDPoly"` in `binding.rs`, `harness.rs`, and `serve_channel.rs` so every mock board carries the same product string; none of these tests assert product filtering (discovery filters on VID/PID/interface). Do not touch non-identity strings (`"/home/hand/plugin.json"`, socket paths, `"hand"` labels, `HAND PC SDK command line` absence assertions, or `host/crates/hand/src/**`).

6. **Preserve specs and defer hardware/OS checks explicitly.** Do not edit `openspec/specs/device-identity/spec.md` during implementation; the delta carries the four MODIFIED requirements in full and leaves `Composite interface naming and numbering` out. Physical-board USB enumeration, `DAP_Info` `0x01`/`0x02`/`0x03`, REPL banner/`_machine`/`sys.platform` checks, and native Windows execution are recorded as `Not verified (<reason>)` and listed as post-change manual verification.

## Risks / Trade-offs

- [External scripts or tools match `Xiaomi`, `HAND` product, or `Xiaomi HAND` strings] → Expected **BREAKING** identity change; VID/PID and interface numbers are unchanged so VID/PID-based discovery and drivers keep binding; document the new strings in release/handoff notes.
- [Over-broad search-and-replace renames `HAND` identifiers, CLI name, `sys.platform`, or legal/abbreviation text] → Restrict edits to the exact files and string literals listed in tasks and verify non-goals via targeted `git diff` / `git status` checks.
- [UF2 program name confused with program description in offline checks] → `picotool info -a` checks assert `HANDPoly firmware for <board>` for description and `hand-fw-<board>` for program name/artifact filename separately.
- [Behavior verified only in cross-compiled artifacts and host unit tests] → Report firmware board behavior and Windows execution explicitly as `Not verified` rather than claiming native execution coverage.

## Migration Plan

1. Apply README header edits, firmware string literal changes, and daemon test fixture/expectation updates together so tests and specs agree on the same values.
2. Run focused host tests and firmware builds for `hand_rp2354b` and `pico2`, then full workspace gates and offline `picotool info -a` checks on this Linux host.
3. Deployment to a board requires flashing the rebuilt UF2 (BOOTSEL or `picotool` >= 2.3.0); no host configuration, state directory, wire protocol, or `Cargo.lock` migration is needed. Boards running older firmware continue to report the old strings until reflashed; host discovery by VID/PID is unaffected either way.
4. Rollback is reverting the string literal/test edits and reflashing the prior UF2; no persistent on-board data format changes.
5. Manual post-change checks (outside automated `Verify:`): connect a reflashed board on Linux/Windows/macOS, confirm USB manufacturer/product are `HANDPoly`, `DAP_Info` `0x01`/`0x02` return `HANDPoly` and `0x03` matches the 16-hex-digit serial, REPL banner and `sys.implementation._machine` contain `HANDPoly with RP2350` while `sys.platform == "hand"`, and run native Windows host gates.
