# Remove the HAND_CTL_LOOPBACK build option

## Why

`HAND_CTL_LOOPBACK` is a pre-RPC bring-up aid: it made the control link (CDC 1)
echo every received byte back to the host. The control link is now a real
transport (a 256-byte RX ring drained by `hand_ctl_read()`, plus `hand_ctl_write()`
used by the core-1 health line), the option is `OFF` in every shipped build, and
nothing in `tools/` or the host scripts ever sets it. What is left is dead
configuration surface: a CMake `option()`, a `#ifndef` default shim, and a
conditional branch inside `hand_ctl_poll()`'s bounded read loop, i.e. exactly the
code that will be in the way when the RPC protocol lands. A switch that only
traps hosts is worse than no switch.

## What Changes

- **BREAKING (build configuration only)**: delete `option(HAND_CTL_LOOPBACK ...)`
  and its `if(HAND_CTL_LOOPBACK)` → `target_compile_definitions(...)` block from
  `CMakeLists.txt`. `-DHAND_CTL_LOOPBACK=ON` becomes an unused variable.
- Delete the `#ifndef HAND_CTL_LOOPBACK / #define HAND_CTL_LOOPBACK (0)` shim and
  the `#if HAND_CTL_LOOPBACK hand_ctl_write(buf, n); #endif` echo from
  `port/usb.c` (`hand_ctl_poll()`).
- Keep the control link itself untouched: CDC 1 interface/endpoints, `ctl_ring`,
  `hand_ctl_poll()`, `hand_ctl_connected()`, `hand_ctl_read()`, `hand_ctl_write()`.
  In particular `hand_ctl_write()` stays because `port/core1.c` uses it for the
  `[core1] hb=...`, `[dap] wstk=...` and `[dap] stats` lines (:86, :97, :121).
- No runtime behavior change: the echo was compiled out at the default
  (`HAND_CTL_LOOPBACK` undefined ⇒ 0), so a default build must stay
  byte-identical. There is nothing to change in `port/usb.h`, the host pytest
  suite, or `tools/test_port.sh` (it never compiles `port/usb.c`).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None.

Rationale (required because this change sets `skip_specs: true`): the control
link has no spec today — `openspec/specs/` is empty, and this option is a build
knob, not a behavior any spec could describe. Every supported configuration's
externally observable behavior (USB interfaces, descriptors, control-link bytes
in and out) is unchanged; only the ability to enable an unsupported echo mode
disappears. Writing a `control-link` capability now would mean generating a spec
from code, which `AGENTS.md` forbids.

## Impact

- `CMakeLists.txt` — `HAND_CTL_LOOPBACK` option + define block (~4 lines).
- `port/usb.c` — the default shim comment/define and the two-line `#if` echo in
  `hand_ctl_poll()`.
- Builds that pass `-DHAND_CTL_LOOPBACK=ON` (none in-tree): CMake reports
  "Manually-specified variables were not used by the project" and the echo no
  longer happens. Existing build directories keep a stale, unused cache entry;
  removing it requires nothing more than a reconfigure.
- Not affected: `port/usb.h` API, `port/tusb_config.h` (2 CDC), `port/core1.c`,
  `src/main.c`, DAP path, host tests, `tools/flash.sh`.
- Repo hygiene: the verification builds (`build-before/`, `build-stale/`) stay
  untracked and are not part of this change; `.gitignore` is unchanged relative to
  HEAD, so no commit here may rely on an ignore rule or on `git add -A`.
