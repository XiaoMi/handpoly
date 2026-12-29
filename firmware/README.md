# HAND Firmware

Firmware for **HAND** (*Hardware Automation aNd Debugger*), the board side of a
platform that powers, flashes, monitors and debugs real hardware for an AI agent
or CI job.

This tree is the board half of the HAND repository; the host half lives in
[`host/`](../host/). The control link's wire format and its canonical byte
vectors are owned by the shared [`openspec/`](../openspec/) tree.

## Build and flash

From the repository root, after initializing the pinned dependencies
(`git submodule update --init firmware/lib/...`; see
[`AGENTS.md`](../AGENTS.md)):

```sh
cmake -S firmware -B build/hand_rp2354b -DPICO_BOARD=hand_rp2354b && cmake --build build/hand_rp2354b -j
cmake -S firmware -B build/pico2 -DPICO_BOARD=pico2 && cmake --build build/pico2 -j
picotool load -f -x build/hand_rp2354b/hand-fw-hand_rp2354b.uf2  # or build/pico2/hand-fw-pico2.uf2 — artifacts are board-qualified: hand-fw-<board>.uf2
```

`picotool` >= 2.3.0 and a board are needed for that line; a BOOTSEL
drag-and-drop of the UF2 needs neither.

The normal build is firmware only: it needs no Python, no host C compiler and
no fixture files, and it generates none of them.

## Vector checks

The control-link vectors the firmware is checked against are not committed;
they are generated into the build directory by the shared generator
`scripts/generate-control-link-fixtures.py`. Building the explicit
`hand-test` target generates the full vector set and compiles and runs both
host-side checkers against it:

```sh
cmake --build build/hand_rp2354b --target hand-test
```

Unlike the normal build, that target needs Python 3 (standard library only) and
a host C compiler; either checker's mismatch fails the build.

## Documentation

- [`docs/hand-module.md`](docs/hand-module.md) — the `hand` module plugin
  scripts use: named power rails, the target reset line, the UART mux groups and
  the USB mux.
- [`docs/file-store.md`](docs/file-store.md) — the reserved data region and the
  `fs.*` file store.
