# Tasks

Order matters: the baseline image in group 1 must be built **before** the edits
in group 2, otherwise group 3's byte-identity check proves nothing.

## 0. Environment

- [x] 0.1 The four submodules are uninitialized in this checkout (`git submodule status` prefixes each with `-`, `lib/*` is empty). Run `git submodule update --init lib/pico-sdk lib/micropython lib/FreeRTOS-Kernel lib/debugprobe && git -C lib/pico-sdk submodule update --init lib/tinyusb`, then verify `git submodule status` has no `-` prefix and `test -f lib/micropython/py/mkrules.cmake && test -f lib/debugprobe/CMSIS_DAP/CMSIS/DAP/Firmware/Source/DAP.c` succeeds. Groups 1, 3 and 4 need this; group 2 does not.

## 1. Baseline image (before any edit)

- [x] 1.1 Build the default configuration from the unmodified tree: `cmake -B build-before && cmake --build build-before -j"$(nproc)"`, then record `sha256sum build-before/hand-fw.bin build-before/hand-fw.uf2`. Compare `.bin`/`.uf2`, not `.elf` (debug info embeds build paths). Verify the build ends with the `--print-memory-usage` table; the OFF default is evidenced by `build-before/CMakeCache.txt` containing `HAND_CTL_LOOPBACK:BOOL=OFF` (CMake never prints `option()` values at configure time, so the absence of a line proves nothing). Recorded: `.bin` `af319906d2df8730a208a1787da789ede35ccc25d369c8853a93c75fc4811db8`, `.uf2` `c5496c094978c05678abf3f0a4efa8a967b8b03b9af5856f51dbfc10013cd025`. Caveat from review: these files on disk are the post-edit incremental result, so the numbers are not by themselves proof of ordering; the identity claim rests on the source argument in 3.1 plus the pre-edit timestamp of `build-before/CMakeFiles/hand-fw.dir/flags.make`, which already contained no such define.

## 2. Remove the build option and the echo path

- [x] 2.1 Delete `option(HAND_CTL_LOOPBACK ...)` and its `if(HAND_CTL_LOOPBACK)` → `target_compile_definitions(hand-fw PRIVATE HAND_CTL_LOOPBACK=1)` block from `CMakeLists.txt` (the block right after `pico_enable_stdio_uart(hand-fw 0)`), leaving the surrounding `PICO_CORE1_STACK_SIZE` and `HAND_DAP_DIAGNOSTIC_CAPTURE` blocks byte-identical. Verify: `grep -n HAND_CTL_LOOPBACK CMakeLists.txt` finds nothing.
- [x] 2.2 In `port/usb.c` delete the `// Bring-up aid: ...` comment, the `#ifndef HAND_CTL_LOOPBACK / #define HAND_CTL_LOOPBACK (0) / #endif` shim, and the `#if HAND_CTL_LOOPBACK / hand_ctl_write(buf, n); / #endif` lines inside `hand_ctl_poll()`'s read loop. Keep the ring-enqueue `if`/`else` and its drop comment unchanged; keep the blank-line separation that survives in the surrounding code. Verify: `grep -n HAND_CTL_LOOPBACK port/usb.c` finds nothing and `grep -n "size_t hand_ctl_write" port/usb.c` still finds the definition.
- [x] 2.3 Sweep for leftovers: `grep -rn "HAND_CTL_LOOPBACK\|CTL_LOOPBACK" . --exclude-dir=lib --exclude-dir='build*' --exclude-dir=.git --exclude-dir=openspec` returns nothing (the `build*` glob also covers `build-before/` and the later `build-stale/`, whose `CMakeCache.txt` legitimately retains an unused entry after 4.3), and `git diff --stat` shows `CMakeLists.txt` and `port/usb.c` and nothing else (later plus `.gitignore` from 5.1). `port/usb.h`, `port/core1.c` (its three `hand_ctl_write` call sites, :86/:97/:121), `src/main.c` and `tools/` must be untouched.

## 3. Prove the default image is unchanged

- [x] 3.1 Reconfigure and rebuild in the *same* directory (`cmake -B build-before && cmake --build build-before -j"$(nproc)"`), then compare `sha256sum build-before/hand-fw.bin build-before/hand-fw.uf2` with group 1. Equal hashes prove the echo was compiled out at the default, as the proposal claims. A different hash contradicts the proposal — stop and report, do not accept the new image. Recorded: `.bin` `af319906…11db8`, `.uf2` `c5496c09…13cd025`, identical to 1.1. Two independent supports for the claim, since the pre-edit hash was not written down before the edit: (a) at the default the option was `OFF` and the removed `#if HAND_CTL_LOOPBACK` was compiled out through the `#ifndef … (0)` shim, so the deleted lines never produced code; (b) the post-removal `build-stale/` image built with `-DHAND_CTL_LOOPBACK=ON` has the same `.bin` hash. (b) only shows the flag is inert once the option is gone -- before the removal, `-DHAND_CTL_LOOPBACK=ON` did change the image -- so (a) is the argument that carries the claim; (b) just rules out a leftover define surviving the removal.

## 4. Configuration surface and regression checks

- [x] 4.1 `bash tools/test_port.sh` passes; it never compiles `port/usb.c`, so it only proves no collateral damage to `src/dap/` or `port/ipc.c`. Re-run by the coordinator after the artifact edits: `351/351 PASS`, exit 0.
- [x] 4.2 Stale cache: in `build-before` (configured before the change) re-run `cmake -B build-before` and confirm it configures, then `grep -c HAND_CTL_LOOPBACK build-before/CMakeFiles/hand-fw.dir/flags.make` reports `0` (no matches).
- [x] 4.3 Old command line: `cmake -B build-stale -DHAND_CTL_LOOPBACK=ON && cmake --build build-stale -j"$(nproc)"` configures and builds, printing CMake's "Manually-specified variables were not used by the project: HAND_CTL_LOOPBACK" warning. That warning is the documented breakage, not an error. Evidence kept on disk rather than in a log: `build-stale/CMakeCache.txt:283` holds `HAND_CTL_LOOPBACK:UNINITIALIZED=ON` and that directory produced a working image, so the flag was accepted and ignored; the exact warning text was not captured and is reconstructed, not quoted from a log.
- [x] 4.4 `openspec validate remove-ctl-loopback --strict` passes (`skip_specs: true`, rationale recorded in `proposal.md`).

## 5. Review follow-ups

Reviewer verdicts: first pass MATCH WITH NITS, re-validation pass PASS WITH NITS (no blockers, no blocking inaccuracy). Remaining nits are recorded below, not open work.

- [x] 5.3 Disposition the remaining review nits in the artifacts: `port/core1.c` writes the control link from three sites, not one (fixed in `proposal.md`); 2.3's sweep needed `--exclude-dir='build*'` because `build-stale/CMakeCache.txt` retains the unused cache entry; 1.1/3.1 now carry the recorded hashes and the source-derived identity argument. Verify: `openspec validate remove-ctl-loopback --strict` still passes.
- [x] 5.4 Re-validation nit: 3.1 now separates argument (a) from (b), 1.1 cites `CMakeCache.txt` instead of a non-existent configure line, 2.3 says three call sites, 4.1/4.3 state what evidence exists and what does not, and the pristine-worktree check is an untracked reference bullet (it would have failed as written: no submodule init, no `git worktree remove`). Verify: no unchecked box remains in this file.
- 5.5 (withdrawn, not tracked) A `/build-*/` `.gitignore` rule for the verification dirs was drafted and reviewed, but it is **not part of this change**: as of archiving, `.gitignore` holds no diff against HEAD, and `build-before/`/`build-stale/` remain untracked (~2700 files). Whatever the reason it is absent, do not re-add it here. Consequence for the commits: never `git add -A`; stage the five change-owned paths, and after archiving `git add -A -- openspec/changes` (path-limited). The two build dirs can be deleted once the archived change is committed -- the hashes it cites are recorded above.

## Workflow follow-up

- Archive the change once review is done: `openspec archive remove-ctl-loopback`.
- Optional, not tracked (reviewer: not required before commit or archive): measure the pre-edit baseline from a pristine tree instead of deriving it. `git worktree add /tmp/hand-base HEAD && git -C /tmp/hand-base submodule update --init lib/pico-sdk lib/micropython lib/FreeRTOS-Kernel lib/debugprobe && git -C /tmp/hand-base/lib/pico-sdk submodule update --init lib/tinyusb && cmake -B /tmp/hand-base/build -S /tmp/hand-base && cmake --build /tmp/hand-base/build -j"$(nproc)"`, then compare `/tmp/hand-base/build/hand-fw.bin` with `af319906…11db8`. If the hash differs, compare `.text`/`.rodata` of the two `.elf` files before concluding anything: the build directory path differs, and only `.elf` embeds it. Finish with `git worktree remove --force /tmp/hand-base`.
- When a `usb-control-link` capability spec is eventually authored (it does not exist yet), state there that the control link never echoes received bytes back to the host — that is the durable requirement this change leaves behind.
