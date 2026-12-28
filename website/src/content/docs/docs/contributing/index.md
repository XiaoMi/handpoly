---
title: Contributing
description: Find the project specifications, run host checks and build firmware for your board.
sidebar:
  label: Overview
  order: 1
---

## Repository layout

- `host/crates/` — the Rust workspace: `hand`, `hand-daemon`, `hand-control-link`, `hand-contracts`, `hand-test-support`.
- `firmware/` — firmware for HANDPoly and Raspberry Pi Pico 2 (C, FreeRTOS, TinyUSB, CMSIS-DAP, MicroPython). Submodules live in `firmware/lib/`.
- `openspec/` contains the behavior specifications in `openspec/specs/` and the reference byte sequences for the control link in `openspec/fixtures/`.
- `doc/` — architecture, hardware and testing docs.
- `website/` — this site.

## Host workspace

After cloning the repository, run this command once to enable its Git hooks.

```bash
git config core.hooksPath .githooks
```

Run the workspace checks from the repository root.

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps --document-private-items
```

On Linux, set `TMPDIR=/tmp` for the test command. This keeps temporary socket paths in the daemon tests within the system's length limit.

## Firmware

```bash
git submodule update --init firmware/lib/pico-sdk firmware/lib/FreeRTOS-Kernel \
  firmware/lib/micropython firmware/lib/qcbor firmware/lib/debugprobe
git -C firmware/lib/pico-sdk submodule update --init lib/tinyusb
```

Choose the commands for your board. Flash the UF2 with `picotool` 2.3.0 or later, or copy it to the board in BOOTSEL mode.

### HANDPoly

```bash
cmake -S firmware -B build/hand_rp2354b -DPICO_BOARD=hand_rp2354b && cmake --build build/hand_rp2354b -j
picotool load -f -x build/hand_rp2354b/hand-fw-hand_rp2354b.uf2
```

### Raspberry Pi Pico 2

```bash
cmake -S firmware -B build/pico2 -DPICO_BOARD=pico2 && cmake --build build/pico2 -j
picotool load -f -x build/pico2/hand-fw-pico2.uf2
```

## Contracts

The specifications in `openspec/specs/` define the behavior that implementations must follow. OpenSpec also defines the control link's wire format and maintains its test fixtures. See [doc/testing.md](%REPO%/blob/main/doc/testing.md) and [doc/design.md](%REPO%/blob/main/doc/design.md) for details.

## This site

The Astro site lives in `website/` and uses Starlight for documentation. To preview it locally, run the following commands.

```bash
cd website
npm install
npm run dev      # http://localhost:4321/
```

`npm run build` regenerates the CLI reference from `host/crates/hand/src/skill.md` and checks all internal links. Local builds use the root path. The Pages workflow sets `BASE_PATH=/handpoly` to serve the site under the project path.

Follow these conventions when editing the docs.

- Omit the base path from internal links, as in `[Install](/docs/getting-started/install/)`.
- Use `%REPO%` for repository links, as in `[doc/hardware.md](%REPO%/blob/main/doc/hardware.md)`.
- Save Chinese translations in `src/content/docs/zh-cn/docs/` under the same file names as the English pages. If a translation is missing, the site displays the English page.
